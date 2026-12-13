//! The menu bar's icon, through AppKit: an `NSStatusItem` with a menu
//! whose delegate fills it each time it opens. A click on a row comes
//! back as its tag, a [`Command`], and runs in the app.
//!
//! All on the main thread, as GPUI runs there too. AppKit calls the
//! delegate while it handles a click in the menu bar, outside GPUI's
//! work, so the app is free to update then.

use std::cell::RefCell;

use gpui_kit::{App, AsyncApp};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{AllocAnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSControlStateValueOff, NSControlStateValueOn, NSImage, NSMenu, NSMenuDelegate,
    NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{NSBundle, NSData, NSError, NSObjectProtocol, NSSize, NSString};
use objc2_user_notifications::{UNAuthorizationOptions, UNUserNotificationCenter};

use super::{Command, Line, lines, run, snapshot};

const GLYPH: &[u8] = include_bytes!("../../icon/glyph.png");
const GLYPH_DOT: &[u8] = include_bytes!("../../icon/glyph-dot.png");
const ICON: &[u8] = include_bytes!("../../icon/kopling.png");

struct Bar {
    item: Retained<NSStatusItem>,
    target: Retained<Target>,
    /// Kept: the item holds its menu, but not the menu its delegate.
    _menu: Retained<NSMenu>,
    glyph: Retained<NSImage>,
    dot: Retained<NSImage>,
    icon: Retained<NSImage>,
    app: AsyncApp,
    /// The dot shows.
    unseen: bool,
}

thread_local! {
    static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and Target has
    // no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KoplingStatusTarget"]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    unsafe impl NSMenuDelegate for Target {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            fill(menu);
        }
    }

    impl Target {
        #[unsafe(method(clicked:))]
        fn clicked(&self, item: &NSMenuItem) {
            if let Some(command) = Command::of_tag(item.tag())
                && let Some(app) = app()
            {
                app.update(|cx| run(command, cx));
            }
        }
    }
);

impl Target {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

/// The app, out of `BAR`: running a command may need `BAR` again.
fn app() -> Option<AsyncApp> {
    BAR.with_borrow(|bar| bar.as_ref().map(|b| b.app.clone()))
}

fn image(bytes: &[u8], points: f64, template: bool) -> Option<Retained<NSImage>> {
    let data = NSData::with_bytes(bytes);
    let image = NSImage::initWithData(NSImage::alloc(), &data)?;
    image.setSize(NSSize::new(points, points));
    image.setTemplate(template);
    Some(image)
}

/// Puts the icon in the menu bar, for as long as the app runs.
pub fn start(cx: &mut App) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    ask_for_badges();
    let (Some(glyph), Some(dot), Some(icon)) = (
        image(GLYPH, 18.0, true),
        image(GLYPH_DOT, 18.0, true),
        image(ICON, 20.0, false),
    ) else {
        kopling_log::error!("menu bar: couldn't read the icons");
        return;
    };
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    if let Some(button) = item.button(mtm) {
        button.setImage(Some(&glyph));
        button.setToolTip(Some(&NSString::from_str("kopling")));
    }
    let target = Target::new(mtm);
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    menu.setDelegate(Some(ProtocolObject::from_ref(&*target)));
    item.setMenu(Some(&menu));
    BAR.set(Some(Bar {
        item,
        target,
        _menu: menu,
        glyph,
        dot,
        icon,
        app: cx.to_async(),
        unseen: false,
    }));
}

/// Shows the dot or not.
fn set_unseen(unseen: bool) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    BAR.with_borrow_mut(|bar| {
        let Some(bar) = bar else { return };
        if bar.unseen == unseen {
            return;
        }
        bar.unseen = unseen;
        if let Some(button) = bar.item.button(mtm) {
            button.setImage(Some(if unseen { &bar.dot } else { &bar.glyph }));
        }
    });
}

fn active() -> bool {
    MainThreadMarker::new().is_some_and(|mtm| NSApplication::sharedApplication(mtm).isActive())
}

/// A notification came: the dot shows, unless you're in the app.
pub fn unseen(_: &mut App) {
    if !active() {
        set_unseen(true);
    }
}

/// Asks macOS whether kopling may put a count on its Dock icon, along
/// with the alerts and sounds GPUI asks for. Without it, macOS hides the
/// count. It asks the person once; after that it only answers. Only from
/// the app's bundle: without one, macOS has no app to ask for.
fn ask_for_badges() {
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        return;
    }
    let done = block2::RcBlock::new(|granted: objc2::runtime::Bool, error: *mut NSError| {
        // SAFETY: when not null, `error` is a valid NSError while this runs.
        match unsafe { error.as_ref() } {
            Some(e) => kopling_log::warn!(
                "asking for Dock badges failed: {}",
                e.localizedDescription()
            ),
            None => kopling_log::info!("Dock badges allowed: {}", granted.as_bool()),
        }
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Badge
                | UNAuthorizationOptions::Alert
                | UNAuthorizationOptions::Sound,
            &done,
        );
    // What the person allowed, in System Settings › Notifications: a
    // badge shows only with "Badge application icon" on.
    let settings = block2::RcBlock::new(
        |settings: std::ptr::NonNull<objc2_user_notifications::UNNotificationSettings>| {
            // SAFETY: macOS hands a valid settings object to this block.
            let settings = unsafe { settings.as_ref() };
            kopling_log::info!(
                "notification settings: authorization {} (2 is allowed), badge {} (2 is on, 1 is off)",
                settings.authorizationStatus().0,
                settings.badgeSetting().0
            );
        },
    );
    UNUserNotificationCenter::currentNotificationCenter()
        .getNotificationSettingsWithCompletionHandler(&settings);
}

/// The red count on the Dock icon: `label`, or none.
pub fn badge(label: Option<String>) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let tile = NSApplication::sharedApplication(mtm).dockTile();
    let label = label.map(|l| NSString::from_str(&l));
    tile.setBadgeLabel(label.as_deref());
}

/// The dot goes once you're back in the app. Called now and then.
pub fn back() {
    if active() {
        set_unseen(false);
    }
}

/// Fills the menu as it opens, with what is true now.
fn fill(menu: &NSMenu) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    set_unseen(false);
    let Some(app) = app() else { return };
    let snapshot = app.update(snapshot);
    let Some((target, icon)) =
        BAR.with_borrow(|bar| bar.as_ref().map(|b| (b.target.clone(), b.icon.clone())))
    else {
        return;
    };
    menu.removeAllItems();
    for line in lines(&snapshot) {
        let row = match line {
            Line::Separator => {
                menu.addItem(&NSMenuItem::separatorItem(mtm));
                continue;
            }
            Line::Row(row) => row,
        };
        let action = row.does.map(|_| sel!(clicked:));
        // SAFETY: `clicked:` is Target's, and Target outlives the menu:
        // `BAR` holds both for as long as the app runs.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(&row.title),
                action,
                &NSString::from_str(row.key),
            )
        };
        if let Some(does) = row.does {
            unsafe { item.setTarget(Some(&target)) };
            item.setTag(does.tag());
        }
        item.setEnabled(row.does.is_some());
        item.setState(if row.checked {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        if row.icon {
            item.setImage(Some(&icon));
        }
        menu.addItem(&item);
    }
}

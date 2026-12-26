//! The steps, in order. No GPUI, so `rustc --test` runs it on its own.

/// A step of the setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Welcome,
    Look,
    /// GitHub and GitLab. Only when the build has one of them.
    Accounts,
    Agents,
    Done,
}

/// The steps, in order. The accounts' step is there only when `hosts`: the
/// build has a code host.
pub fn steps(hosts: bool) -> Vec<Step> {
    [
        Some(Step::Welcome),
        Some(Step::Look),
        hosts.then_some(Step::Accounts),
        Some(Step::Agents),
        Some(Step::Done),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The next step. `None` past the last, so the caller stays.
pub fn next(step: Step, hosts: bool) -> Option<Step> {
    steps(hosts).into_iter().skip_while(|s| *s != step).nth(1)
}

/// The step before. `None` before the first.
pub fn back(step: Step, hosts: bool) -> Option<Step> {
    let all = steps(hosts);
    let at = all.iter().position(|s| *s == step)?;
    if at == 0 { None } else { Some(all[at - 1]) }
}

/// Which step: `Step 2 of 5`, for a step, and whether the accounts show.
/// `Step {n} of {total}`, where {total} is 4 with no accounts' step, 5 with.
pub fn count(step: Step, hosts: bool) -> String {
    let all = steps(hosts);
    let at = all.iter().position(|s| *s == step).unwrap_or(0);
    format!("Step {} of {}", at + 1, all.len())
}

/// The step's title: a line of its own, as in the dialog.
pub fn title(step: Step) -> &'static str {
    match step {
        Step::Welcome => "Welcome to kopling",
        Step::Look => "Look and editor",
        Step::Accounts => "Connect your accounts",
        Step::Agents => "Set up your agent",
        Step::Done => "You're set",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_in_order() {
        use Step::*;
        assert_eq!(
            steps(true),
            [Welcome, Look, Accounts, Agents, Done].to_vec()
        );
        assert_eq!(steps(false), [Welcome, Look, Agents, Done].to_vec());
    }

    #[test]
    fn skips_the_accounts_with_no_host() {
        assert_eq!(next(Step::Look, false), Some(Step::Agents));
        assert_eq!(back(Step::Agents, false), Some(Step::Look));
        assert_eq!(next(Step::Done, true), None);
    }

    #[test]
    fn back_and_next() {
        assert_eq!(next(Step::Welcome, true), Some(Step::Look));
        assert_eq!(back(Step::Welcome, true), None);
        assert_eq!(next(Step::Accounts, true), Some(Step::Agents));
        assert_eq!(back(Step::Accounts, true), Some(Step::Look));
    }

    #[test]
    fn count_shows_where_you_are() {
        assert_eq!(count(Step::Look, true), "Step 2 of 5");
        assert_eq!(count(Step::Look, false), "Step 2 of 4");
    }

    #[test]
    fn count_shows_the_first_and_the_last() {
        assert_eq!(count(Step::Welcome, true), "Step 1 of 5");
        assert_eq!(count(Step::Done, true), "Step 5 of 5");
        assert_eq!(count(Step::Done, false), "Step 4 of 4");
    }

    #[test]
    fn title_names_the_step() {
        assert_eq!(title(Step::Welcome), "Welcome to kopling");
        assert_eq!(title(Step::Accounts), "Connect your accounts");
        assert_eq!(title(Step::Agents), "Set up your agent");
        assert_eq!(title(Step::Done), "You're set");
    }

    #[test]
    fn every_step_has_a_title() {
        for s in steps(true) {
            assert!(!title(s).is_empty());
            assert!(count(s, true).starts_with("Step "));
        }
    }
}

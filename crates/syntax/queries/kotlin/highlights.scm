; Written for tree-sitter-kotlin-ng, which ships no queries.
; Later patterns win, so the general ones come first.

(identifier) @variable

(user_type
  (identifier) @type)

(class_declaration
  name: (identifier) @type)

(object_declaration
  name: (identifier) @type)

(type_alias
  type: (identifier) @type)

(enum_entry
  (identifier) @constant)

(function_declaration
  name: (identifier) @function)

(call_expression
  .
  (identifier) @function)

(call_expression
  (navigation_expression
    (identifier) @function.method .))

(navigation_expression
  (identifier) @property .)

(parameter
  (identifier) @variable.parameter)

(class_parameter
  (identifier) @variable.parameter)

(annotation) @attribute

(label) @label

(this_expression) @variable.builtin
(super_expression) @variable.builtin

[
  (line_comment)
  (block_comment)
  (shebang)
] @comment

[
  (string_literal)
  (multiline_string_literal)
  (character_literal)
] @string

(escape_sequence) @string.escape

(interpolation
  [
    "${"
    "}"
  ] @punctuation.special)

[
  (number_literal)
  (float_literal)
] @number

[
  (class_modifier)
  (function_modifier)
  (inheritance_modifier)
  (member_modifier)
  (parameter_modifier)
  (platform_modifier)
  (property_modifier)
  (reification_modifier)
  (variance_modifier)
  (visibility_modifier)
] @keyword

[
  "as"
  "by"
  "catch"
  "class"
  "companion"
  "constructor"
  "do"
  "else"
  "enum"
  "finally"
  "for"
  "fun"
  "get"
  "if"
  "import"
  "in"
  "init"
  "interface"
  "is"
  "object"
  "package"
  "return"
  "set"
  "throw"
  "try"
  "typealias"
  "val"
  "var"
  "when"
  "where"
  "while"
] @keyword

[
  "("
  ")"
  "["
  "]"
  "{"
  "}"
] @punctuation.bracket

[
  ","
  "."
  ":"
  ";"
] @punctuation.delimiter

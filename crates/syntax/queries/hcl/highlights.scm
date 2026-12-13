; tree-sitter-hcl ships no highlights query. Earlier patterns win.

(comment) @comment

[
  "for"
  "endfor"
  "in"
  "if"
  "else"
  "endif"
] @keyword

(block (identifier) @keyword)

(function_call (identifier) @function)

(attribute (identifier) @property)
(object_elem key: (expression (variable_expr (identifier) @property)))
(get_attr (identifier) @property)

(variable_expr (identifier) @variable.builtin
  (#any-of? @variable.builtin "var" "local" "module" "data" "path" "terraform" "each" "count" "self"))

(for_intro (identifier) @variable)
(variable_expr (identifier) @variable)

(bool_lit) @boolean
(null_lit) @constant.builtin
(numeric_lit) @number

[
  (string_lit)
  (quoted_template)
  (heredoc_template)
] @string

[
  (heredoc_identifier)
  (heredoc_start)
] @punctuation.delimiter

[
  (template_interpolation_start)
  (template_interpolation_end)
  (template_directive_start)
  (template_directive_end)
  (strip_marker)
] @punctuation.special

[
  "("
  ")"
  "["
  "]"
  "{"
  "}"
] @punctuation.bracket

[
  "."
  ".*"
  ","
  "[*]"
] @punctuation.delimiter

[
  (ellipsis)
  "\?"
  "=>"
] @punctuation.special

[
  ":"
  "="
] @punctuation

[
  "!"
  "*"
  "/"
  "%"
  "+"
  "-"
  ">"
  ">="
  "<"
  "<="
  "=="
  "!="
  "&&"
  "||"
] @operator

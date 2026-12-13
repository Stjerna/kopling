; Written for tree-sitter-highlight. The upstream query is written for
; Neovim, which ranks overlapping patterns differently.
; Later patterns win, so the general ones come first.

(variable) @variable

(name) @type

(constructor) @constructor

(module) @module

[
  (operator)
  (constructor_operator)
  "="
  "::"
  "->"
  "<-"
  "=>"
  "|"
  "\\"
] @operator

(function
  patterns: (patterns
    (_) @variable.parameter))

(signature
  name: (variable) @function)

(function
  name: (variable) @function)

(bind
  name: (variable) @function)

(apply
  function: (variable) @function)

(apply
  function: (qualified
    (variable) @function))

[
  (comment)
  (haddock)
] @comment

(pragma) @attribute

[
  (string)
  (char)
  (quasiquote)
] @string

[
  (integer)
  (float)
] @number

[
  "as"
  "case"
  "class"
  "data"
  "default"
  "deriving"
  "do"
  "else"
  "family"
  "forall"
  "foreign"
  "hiding"
  "if"
  "import"
  "in"
  "infix"
  "infixl"
  "infixr"
  "instance"
  "let"
  "mdo"
  "module"
  "newtype"
  "of"
  "pattern"
  "qualified"
  "then"
  "type"
  "where"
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
  ";"
] @punctuation.delimiter

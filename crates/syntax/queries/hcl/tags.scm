; tree-sitter-hcl ships no tags query. Terraform names things with block
; labels, like `resource "aws_instance" "web"`, and uses them as
; `aws_instance.web`, `var.region` or `local.name`. The last label is the
; name.
;
; The block type is captured as `@doc` only so `#eq?` can test it:
; tree-sitter-tags rejects other capture names, and we never read docs.

(block
  (identifier) @doc
  (string_lit) .
  (string_lit (template_literal) @name) .
  (block_start)
  (#eq? @doc "resource")) @definition.resource

(block
  (identifier) @doc
  (string_lit) .
  (string_lit (template_literal) @name) .
  (block_start)
  (#eq? @doc "data")) @definition.data

(block
  (identifier) @doc
  .
  (string_lit (template_literal) @name) .
  (block_start)
  (#eq? @doc "variable")) @definition.variable

(block
  (identifier) @doc
  .
  (string_lit (template_literal) @name) .
  (block_start)
  (#eq? @doc "output")) @definition.output

(block
  (identifier) @doc
  .
  (string_lit (template_literal) @name) .
  (block_start)
  (#eq? @doc "module")) @definition.module

; Each attribute in `locals { name = ... }`, used as `local.name`.
(block
  (identifier) @doc
  (body
    (attribute
      (identifier) @name) @definition.local)
  (#eq? @doc "locals"))

; Any other labeled block, like `provider "aws"` or Nomad's `job "web"`.
(block
  (identifier) @doc
  (string_lit (template_literal) @name) .
  (block_start)
  (#not-any-of? @doc "resource" "data" "variable" "output" "module")) @definition.block

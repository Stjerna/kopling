; tree-sitter-sequel ships no tags query. Tables, views, functions, types
; and sequences are the names other statements use. Indexes and triggers
; are left out: nothing refers to them by name.

(create_table
  (object_reference
    name: (identifier) @name)) @definition.table

(create_view
  (object_reference
    name: (identifier) @name)) @definition.view

(create_materialized_view
  (object_reference
    name: (identifier) @name)) @definition.view

(create_function
  (object_reference
    name: (identifier) @name)) @definition.function

(create_type
  (object_reference
    name: (identifier) @name)) @definition.type

(create_sequence
  (object_reference
    name: (identifier) @name)) @definition.sequence

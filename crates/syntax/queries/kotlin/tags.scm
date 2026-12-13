; Written for tree-sitter-kotlin-ng, which ships no queries.

(class_declaration
  name: (identifier) @name) @definition.class

(object_declaration
  name: (identifier) @name) @definition.class

(companion_object
  name: (identifier) @name) @definition.class

(function_declaration
  name: (identifier) @name) @definition.function

(type_alias
  type: (identifier) @name) @definition.type

(source_file
  (property_declaration
    (variable_declaration
      (identifier) @name)) @definition.constant)

(class_body
  (property_declaration
    (variable_declaration
      (identifier) @name)) @definition.field)

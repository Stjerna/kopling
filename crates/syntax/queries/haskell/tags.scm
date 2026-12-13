; Top-level definitions only: local `where` bindings are not worth linking.

(declarations
  (function
    name: (variable) @name) @definition.function)

(declarations
  (bind
    name: (variable) @name) @definition.function)

(declarations
  (data_type
    name: (name) @name) @definition.class)

(declarations
  (newtype
    name: (name) @name) @definition.class)

(declarations
  (type_synonym
    name: (name) @name) @definition.type)

(declarations
  (type_family
    name: (name) @name) @definition.type)

(declarations
  (class
    name: (name) @name) @definition.interface)

(data_constructor
  constructor: (prefix
    name: (constructor) @name)) @definition.constructor

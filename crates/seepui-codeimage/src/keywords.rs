//! Per-language keyword, type, and constant tables used by the generic highlighter.

pub(crate) const RUST_KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
    "extern", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut",
    "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait", "type",
    "unsafe", "use", "where", "while", "yield",
];
pub(crate) const RUST_TYPES: &[&str] = &[
    "bool", "char", "str", "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32",
    "u64", "u128", "usize", "f32", "f64", "String", "Vec", "Option", "Result", "Box", "Rc",
    "Arc", "HashMap", "HashSet", "BTreeMap", "RefCell", "Cell", "Mutex", "Path", "PathBuf",
];
pub(crate) const RUST_CONSTANTS: &[&str] = &["true", "false", "Some", "None", "Ok", "Err"];

pub(crate) const PYTHON_KEYWORDS: &[&str] = &[
    "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
    "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is",
    "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while", "with",
    "yield", "match", "case",
];
pub(crate) const PYTHON_TYPES: &[&str] = &[
    "int", "float", "str", "bool", "list", "dict", "set", "tuple", "object", "bytes",
    "Optional", "List", "Dict", "Tuple", "Any", "Callable",
];
pub(crate) const PYTHON_CONSTANTS: &[&str] = &["True", "False", "None", "self", "cls"];

pub(crate) const JS_KEYWORDS: &[&str] = &[
    "async", "await", "break", "case", "catch", "class", "const", "continue", "debugger",
    "default", "delete", "do", "else", "export", "extends", "finally", "for", "from",
    "function", "get", "if", "import", "in", "instanceof", "let", "new", "of", "return",
    "set", "static", "super", "switch", "this", "throw", "try", "typeof", "var", "void",
    "while", "with", "yield", "as", "interface", "type", "enum", "implements", "private",
    "protected", "public", "readonly", "declare", "namespace", "abstract", "satisfies",
    "keyof", "infer", "is",
];
pub(crate) const JS_TYPES: &[&str] = &[
    "string", "number", "boolean", "any", "unknown", "never", "void", "object", "symbol",
    "bigint", "undefined", "Record", "Partial", "Promise", "Array", "Map", "Set", "Date",
    "RegExp", "Error",
];
pub(crate) const JS_CONSTANTS: &[&str] = &["true", "false", "null", "undefined", "NaN", "Infinity"];

pub(crate) const GO_KEYWORDS: &[&str] = &[
    "break", "case", "chan", "const", "continue", "default", "defer", "else", "fallthrough",
    "for", "func", "go", "goto", "if", "import", "interface", "map", "package", "range",
    "return", "select", "struct", "switch", "type", "var",
];
pub(crate) const GO_TYPES: &[&str] = &[
    "bool", "byte", "complex64", "complex128", "error", "float32", "float64", "int", "int8",
    "int16", "int32", "int64", "rune", "string", "uint", "uint8", "uint16", "uint32", "uint64",
    "uintptr", "any",
];
pub(crate) const GO_CONSTANTS: &[&str] = &["true", "false", "nil", "iota"];

pub(crate) const C_KEYWORDS: &[&str] = &[
    "auto", "break", "case", "const", "continue", "default", "do", "else", "enum", "extern",
    "for", "goto", "if", "inline", "register", "restrict", "return", "sizeof", "static",
    "struct", "switch", "typedef", "union", "volatile", "while",
];
pub(crate) const C_TYPES: &[&str] = &[
    "char", "double", "float", "int", "long", "short", "signed", "unsigned", "void", "bool",
    "size_t", "ssize_t", "int8_t", "int16_t", "int32_t", "int64_t", "uint8_t", "uint16_t",
    "uint32_t", "uint64_t", "FILE",
];
pub(crate) const C_CONSTANTS: &[&str] = &["NULL", "true", "false"];

pub(crate) const CPP_KEYWORDS: &[&str] = &[
    "alignas", "alignof", "auto", "break", "case", "catch", "class", "const", "constexpr",
    "const_cast", "continue", "decltype", "default", "delete", "do", "dynamic_cast", "else",
    "enum", "explicit", "export", "extern", "final", "for", "friend", "goto", "if", "inline",
    "mutable", "namespace", "new", "noexcept", "operator", "override", "private",
    "protected", "public", "return", "sizeof", "static", "static_cast", "struct", "switch",
    "template", "this", "throw", "try", "typedef", "typeid", "typename", "union", "using",
    "virtual", "volatile", "while",
];
pub(crate) const CPP_TYPES: &[&str] = &[
    "bool", "char", "char8_t", "char16_t", "char32_t", "double", "float", "int", "long",
    "short", "signed", "unsigned", "void", "wchar_t", "size_t", "string", "vector", "map",
    "set", "unordered_map", "unique_ptr", "shared_ptr", "optional", "variant", "pair",
];
pub(crate) const CSHARP_KEYWORDS: &[&str] = &[
    "abstract", "as", "async", "await", "base", "break", "case", "catch", "checked", "class",
    "const", "continue", "default", "delegate", "do", "else", "enum", "event", "explicit",
    "extern", "finally", "fixed", "for", "foreach", "get", "goto", "if", "implicit", "in",
    "interface", "internal", "is", "lock", "namespace", "new", "operator", "out", "override",
    "params", "private", "protected", "public", "readonly", "ref", "return", "sealed", "set",
    "sizeof", "stackalloc", "static", "struct", "switch", "this", "throw", "try", "typeof",
    "unchecked", "unsafe", "using", "var", "virtual", "void", "volatile", "where", "while",
    "yield", "record", "init", "required", "partial",
];
pub(crate) const CSHARP_TYPES: &[&str] = &[
    "bool", "byte", "char", "decimal", "double", "float", "int", "long", "object", "sbyte",
    "short", "string", "uint", "ulong", "ushort", "void", "dynamic", "Task", "List",
    "Dictionary", "IEnumerable", "Exception", "Action", "Func",
];
pub(crate) const CSHARP_CONSTANTS: &[&str] = &["true", "false", "null", "nameof", "default"];

pub(crate) const JAVA_KEYWORDS: &[&str] = &[
    "abstract", "assert", "break", "case", "catch", "class", "const", "continue", "default",
    "do", "else", "enum", "extends", "final", "finally", "for", "goto", "if", "implements",
    "import", "instanceof", "interface", "native", "new", "package", "private", "protected",
    "public", "return", "static", "strictfp", "super", "switch", "synchronized", "this",
    "throw", "throws", "transient", "try", "volatile", "while", "record", "sealed", "yield",
    "var",
];
pub(crate) const JAVA_TYPES: &[&str] = &[
    "boolean", "byte", "char", "double", "float", "int", "long", "short", "void", "String",
    "Integer", "Long", "Double", "Float", "Boolean", "Object", "List", "Map", "Set",
    "ArrayList", "HashMap", "Optional", "Stream", "Exception", "RuntimeException",
];
pub(crate) const JAVA_CONSTANTS: &[&str] = &["true", "false", "null"];

pub(crate) const KOTLIN_KEYWORDS: &[&str] = &[
    "as", "break", "class", "continue", "do", "else", "false", "for", "fun", "if", "in",
    "interface", "is", "null", "object", "package", "return", "super", "this", "throw",
    "true", "try", "typealias", "typeof", "val", "var", "when", "while", "by", "catch",
    "constructor", "delegate", "dynamic", "field", "file", "finally", "get", "import",
    "init", "param", "property", "receiver", "set", "setparam", "value", "where", "abstract",
    "actual", "annotation", "companion", "const", "crossinline", "data", "enum", "expect",
    "external", "final", "infix", "inline", "inner", "internal", "lateinit", "noinline",
    "open", "operator", "out", "override", "private", "protected", "public", "reified",
    "sealed", "suspend", "tailrec", "vararg",
];
pub(crate) const KOTLIN_TYPES: &[&str] = &[
    "Any", "Boolean", "Byte", "Char", "Double", "Float", "Int", "Long", "Nothing", "Short",
    "String", "Unit", "List", "MutableList", "Map", "MutableMap", "Set", "Array", "Sequence",
];
pub(crate) const KOTLIN_CONSTANTS: &[&str] = &["true", "false", "null"];

pub(crate) const SWIFT_KEYWORDS: &[&str] = &[
    "actor", "as", "async", "await", "break", "case", "catch", "class", "continue", "default",
    "defer", "deinit", "do", "else", "enum", "extension", "fallthrough", "fileprivate",
    "final", "for", "func", "get", "guard", "if", "import", "in", "indirect", "infix", "init",
    "inout", "internal", "is", "lazy", "let", "mutating", "nonmutating", "open", "operator",
    "override", "postfix", "prefix", "private", "protocol", "public", "repeat", "required",
    "rethrows", "return", "self", "Self", "set", "some", "static", "struct", "subscript",
    "super", "switch", "throw", "throws", "try", "typealias", "unowned", "var", "weak",
    "where", "while", "willSet", "didSet",
];
pub(crate) const SWIFT_TYPES: &[&str] = &[
    "Any", "AnyObject", "Bool", "Character", "Double", "Float", "Int", "Int8", "Int16",
    "Int32", "Int64", "String", "Substring", "UInt", "Array", "Dictionary", "Set", "Optional",
    "Result", "Void", "View",
];
pub(crate) const SWIFT_CONSTANTS: &[&str] = &["true", "false", "nil"];

pub(crate) const RUBY_KEYWORDS: &[&str] = &[
    "BEGIN", "END", "alias", "and", "begin", "break", "case", "class", "def", "defined?",
    "do", "else", "elsif", "end", "ensure", "for", "if", "in", "module", "next", "not", "or",
    "redo", "rescue", "retry", "return", "self", "super", "then", "undef", "unless", "until",
    "when", "while", "yield", "require", "require_relative", "include", "extend", "attr_accessor",
    "attr_reader", "attr_writer", "private", "protected", "public", "raise", "lambda", "proc",
];
pub(crate) const RUBY_TYPES: &[&str] = &[
    "Array", "Hash", "String", "Integer", "Float", "Symbol", "Numeric", "Object", "NilClass",
    "TrueClass", "FalseClass", "Range", "Proc", "Time", "File", "Struct",
];
pub(crate) const RUBY_CONSTANTS: &[&str] = &["true", "false", "nil", "self"];

pub(crate) const PHP_KEYWORDS: &[&str] = &[
    "abstract", "and", "array", "as", "break", "callable", "case", "catch", "class", "clone",
    "const", "continue", "declare", "default", "do", "echo", "else", "elseif", "empty",
    "enddeclare", "endfor", "endforeach", "endif", "endswitch", "endwhile", "enum", "extends",
    "final", "finally", "fn", "for", "foreach", "function", "global", "goto", "if",
    "implements", "include", "include_once", "instanceof", "insteadof", "interface", "isset",
    "list", "match", "namespace", "new", "or", "print", "private", "protected", "public",
    "readonly", "require", "require_once", "return", "static", "switch", "throw", "trait",
    "try", "unset", "use", "var", "while", "xor", "yield", "true", "false", "null",
];
pub(crate) const PHP_TYPES: &[&str] = &[
    "bool", "int", "float", "string", "array", "object", "mixed", "void", "never", "iterable",
    "self", "parent", "static",
];
pub(crate) const PHP_CONSTANTS: &[&str] = &["true", "false", "null", "TRUE", "FALSE", "NULL"];

pub(crate) const SHELL_KEYWORDS: &[&str] = &[
    "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac",
    "in", "function", "select", "time", "coproc", "return", "break", "continue", "exit",
    "export", "local", "readonly", "declare", "typeset", "unset", "shift", "source", "alias",
    "eval", "exec", "trap", "set", "test", "true", "false",
];
pub(crate) const SHELL_TYPES: &[&str] = &[];
pub(crate) const SHELL_CONSTANTS: &[&str] = &["true", "false"];

pub(crate) const SQL_KEYWORDS: &[&str] = &[
    "SELECT", "FROM", "WHERE", "INSERT", "INTO", "VALUES", "UPDATE", "SET", "DELETE",
    "CREATE", "TABLE", "ALTER", "DROP", "INDEX", "VIEW", "JOIN", "INNER", "LEFT", "RIGHT",
    "FULL", "OUTER", "ON", "AS", "AND", "OR", "NOT", "NULL", "IS", "IN", "LIKE", "BETWEEN",
    "GROUP", "BY", "ORDER", "HAVING", "LIMIT", "OFFSET", "DISTINCT", "UNION", "ALL", "CASE",
    "WHEN", "THEN", "ELSE", "END", "PRIMARY", "KEY", "FOREIGN", "REFERENCES", "CONSTRAINT",
    "DEFAULT", "UNIQUE", "CHECK", "AUTO_INCREMENT", "EXISTS", "IF", "ASC", "DESC", "COUNT",
    "SUM", "AVG", "MIN", "MAX", "WITH", "RETURNING", "TRUNCATE", "BEGIN", "COMMIT",
    "ROLLBACK", "GRANT", "REVOKE", "EXPLAIN",
];
pub(crate) const SQL_TYPES: &[&str] = &[
    "INT", "INTEGER", "BIGINT", "SMALLINT", "TINYINT", "VARCHAR", "CHAR", "TEXT", "DATE",
    "DATETIME", "TIMESTAMP", "BOOLEAN", "DECIMAL", "FLOAT", "DOUBLE", "BLOB", "JSON",
];
pub(crate) const SQL_CONSTANTS: &[&str] = &["TRUE", "FALSE", "NULL"];

pub(crate) const LUA_KEYWORDS: &[&str] = &[
    "and", "break", "do", "else", "elseif", "end", "for", "function", "goto", "if", "in",
    "local", "not", "or", "repeat", "return", "then", "until", "while",
];
pub(crate) const LUA_TYPES: &[&str] = &["string", "number", "table", "boolean", "function", "nil"];
pub(crate) const LUA_CONSTANTS: &[&str] = &["true", "false", "nil"];

pub(crate) const HASKELL_KEYWORDS: &[&str] = &[
    "as", "case", "class", "data", "default", "deriving", "do", "else", "forall", "foreign",
    "hiding", "if", "import", "in", "infix", "infixl", "infixr", "instance", "let", "module",
    "newtype", "of", "qualified", "then", "type", "where", "family", "role", "pattern",
];
pub(crate) const HASKELL_TYPES: &[&str] = &[
    "Bool", "Char", "Double", "Float", "Int", "Integer", "Maybe", "Either", "IO", "String",
    "List", "Map", "Set", "Word", "Ordering",
];
pub(crate) const HASKELL_CONSTANTS: &[&str] = &["True", "False", "Nothing", "Just", "Left", "Right"];

pub(crate) const HTML_KEYWORDS: &[&str] = &[
    "html", "head", "body", "div", "span", "script", "style", "link", "meta", "title", "a",
    "img", "p", "h1", "h2", "h3", "h4", "h5", "h6", "ul", "ol", "li", "table", "tr", "td",
    "th", "form", "input", "button", "section", "article", "header", "footer", "nav", "main",
    "pre", "code", "br", "hr", "strong", "em", "template", "svg", "path", "canvas",
];
pub(crate) const CSS_AT_RULES: &[&str] = &[
    "media", "import", "keyframes", "font-face", "supports", "layer", "charset", "namespace",
    "container", "property", "page", "scope", "starting-style",
];

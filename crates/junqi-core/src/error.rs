use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError(pub String);

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ValidationError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleError {
    UnresolvedRule(&'static str),
    Unsupported(&'static str),
    Invalid(String),
}
impl fmt::Display for RuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnresolvedRule(name) => write!(f, "UnresolvedRule({name})"),
            Self::Unsupported(name) => write!(f, "unsupported policy: {name}"),
            Self::Invalid(message) => f.write_str(message),
        }
    }
}
impl std::error::Error for RuleError {}

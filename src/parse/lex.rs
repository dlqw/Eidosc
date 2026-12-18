use logos::Logos;

#[derive(Logos, Debug, PartialEq)]
#[logos(skip r"[ \t\r\n]+")]
pub(crate) enum Lex {
    #[regex(r"//[^\r\n]*", allow_greedy = true)]
    Comment,
    #[regex(r"[a-zA-Z_][a-zA-Z_0-9]*")]
    Id,
    #[regex(r"[0-9]+(\.[0-9]+)?([eE][+-]?[0-9]+)?")]
    Number,
    #[regex(r#""([^"\\\r\n]|\\["\\nrt0])*""#)]
    Text,
    #[regex(r"::|:=|->|=>|<-|==|!=|<=|>=|&&|\|\||\.\.|[-+*/%(),.;:=<>{}\[\]@?!$|]")]
    Symbol,
}

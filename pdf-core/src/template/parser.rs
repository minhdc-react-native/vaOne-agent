use serde_json::Value;

use crate::models::TextRun;
use crate::template::{
    evaluator::Evaluator,
    models::FormatterContext,
    tag::{break_lines, Tag, TagStack, LINE_BREAK},
    tokenizer::Token,
};

pub struct Parser;

impl Parser {
    pub fn parse(tokens: &[Token], data: &Value, ctx: FormatterContext) -> Vec<TextRun> {
        let mut runs = Vec::<TextRun>::new();
        let mut tags = TagStack::default();

        for token in tokens {
            let text = match token {
                Token::OpenTag(tag) if Tag::is_break(tag) => LINE_BREAK.to_string(),
                Token::OpenTag(tag) => {
                    tags.open(tag);
                    continue;
                }
                Token::CloseTag(tag) => {
                    tags.close(tag);
                    continue;
                }
                Token::Text(text) if text.is_empty() => continue,
                Token::Text(text) => text.clone(),
                Token::Expression(expr) => {
                    break_lines(&Evaluator::evaluate(expr, data, ctx.clone()).unwrap_or_default())
                }
            };

            runs.push(TextRun {
                text,
                style: tags.style(),
                color: None,
                size: None,
            });
        }

        runs
    }
}

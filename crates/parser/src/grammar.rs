mod expr;
mod stmt;

use crate::parser::marker::CompletedMarker;
use crate::parser::{Expected, Parser};
use syntax::SyntaxConstruct;
use syntax::SyntaxKind;

pub(crate) fn root(p: &mut Parser) -> CompletedMarker {
    let m = p.start();
    while !p.at_end() {
        stmt::block(p);
        if !p.at_end() {
            // Something that closes or continues a block that isn't open
            p.expecting(Expected::Expression);
            p.error();
            p.skip();
        }
    }

    m.complete(p, SyntaxKind::SyntaxConstruct(SyntaxConstruct::Root))
}

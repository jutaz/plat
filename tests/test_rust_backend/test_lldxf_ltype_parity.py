# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: tools.complex_ltype (line type pattern compiler) against Rust.

Mirrors test_019_complex_line_type (the document-free parts; the
`doc.linetypes.new` test needs a Drawing) plus malformed definitions.
"""

from __future__ import annotations

from ezdxf.tools import complex_ltype as C

from ._lldxf import check, new_cases, pairs

CASES, case = new_cases()

DEFS = [
    "A,.25,-.125,.25,-.125,0,-.125",
    'A,.5,-.2,["GAS",STANDARD,S=.1,U=0.0,X=-0.1,Y=-.05],-.25',
    'A, "TEXT, TEXT", 0',
    "A,.25,-.1,[132,ltypeshp.shx,x=-.1,s=.1],-.1,1",
    "A,.15,[132,ltypeshp.shx,s=.25],.15",
    "A,.0001,-.1,[7,ltypeshp.shx,x=-.1,s=.1],-.2,[7,ltypeshp.shx,r=180,x=.1,s=.1],-.1",
    'A,.5,-.2,["HW",STANDARD,S=.1,U=0.0,X=-0.1,Y=-.05],-.2',
    'A,.5,["X",STANDARD,R=45,r=90],.5',
    'A,.5,["X",STANDARD,S=1,S=2],.5',
    'A,.5,["X",STANDARD,Z=1],.5',
    'A,.5,["X",STANDARD,foo,bar],.5',
    'A,.5,["X",STANDARD,foo],.5',
    'A,.5,["X",STANDARD,foo=1=2],.5',
    'A,.5,["X",STANDARD,s=abc],.5',
    'A,.5,["X"],.5',
    'A,.5,["X",STANDARD],.5',
    'A,.5,["X",5,s=1],.5',
    'A,.5,["X]",STANDARD],.5',
    'A,.5,["X"],.5',
    'A,.5,["",STANDARD],.5',
    'A,.5,[BOX,ltypeshp.shx],.5',
    'A,.5,[,x],.5',
    'A,.5,[1],.5',
    'A,.5,[1,[2,x]],.5',
    'A,.5,[1,x',
    'A,.5,[1,x],.5],',
    "A,.5,x],.5",
    "A,.5,foo",
    "A,.5,a=1",
    "A,.5,A,.5",
    "A,A,.5",
    "A",
    "",
    ",",
    ",,",
    " A , .5 , -.5 ",
    "A,1e2,-1E-2,1_0,+.5,5.,\t3\n",
    "A,.5,,.5",
    "1,A,2",
    "B,.5",
    "a,.5",
    'A,"x',
    'A,.5,"x,y',
    'A,"x"",y",.5',
    'A,.5,["a,b",STANDARD,s=.1],.5',
    'A,.5,["a",st,s= .1 ],.5',
    'A,.5,[ "a",st],.5',
    "A,.5,[-1,x],.5",
    "A,.5,[+3,x],.5",
    "A,.5,[1_0,x],.5",
    "A,.5,[0x10,x],.5",
    "A,.5,[1.5,x],.5",
]
for d in DEFS:
    for fn in ("lin_tokenizer", "lin_parser", "lin_compiler"):
        case(fn, d)


def _view_part(part):
    return {
        "type": part.type,
        "value": part.value,
        "font": part.font,
        "tags": pairs(part.tags),
        "ltype_tags": pairs(part.complex_ltype_tags(None)),
    }


def _compile(d):
    return [
        [t[0], t[1]] if not isinstance(t, C.ComplexLineTypePart) else _view_part(t)
        for t in C.lin_compiler(d)
    ]


TABLE = {
    "lin_tokenizer": lambda d: list(C.lin_tokenizer(d)),
    "lin_parser": lambda d: list(C.lin_parser(d)),
    "lin_compiler": _compile,
}


def test_lldxf_ltype_matches_python(tmp_path):
    check(CASES, TABLE, tmp_path)

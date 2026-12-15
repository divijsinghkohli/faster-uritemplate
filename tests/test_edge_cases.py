"""Targeted differential tests for behaviour that random fuzzing rarely hits."""

import collections
import types

import pytest

import faster_uritemplate as fast
import uritemplate as orig
from test_differential import assert_same, compare_template


class Mapping(collections.UserDict):
    pass


@pytest.mark.parametrize(
    "var_dict",
    [
        Mapping({"a": "1", "b": ["x", "y"]}),
        collections.OrderedDict(a="1", b={"k": "v"}),
        collections.defaultdict(lambda: "dflt", a="1"),
        {},
        None,
        Mapping(),
        [1, 2],              # truthy non-mapping: upstream raises in _merge
        types.MappingProxyType({"a": "1"}),
    ],
    ids=repr,
)
def test_var_dict_types(var_dict):
    for tpl in ["{a}{/b*}", "plain", "{?a,b}"]:
        assert_same(lambda: orig.URITemplate(tpl).expand(var_dict), lambda: fast.URITemplate(tpl).expand(var_dict))
        assert_same(lambda: orig.URITemplate(tpl).expand(var_dict, a="kw"), lambda: fast.URITemplate(tpl).expand(var_dict, a="kw"))
        assert_same(lambda: str(orig.partial(tpl, var_dict)), lambda: str(fast.partial(tpl, var_dict)))


@pytest.mark.parametrize(
    "value",
    [
        Mapping({"b": "2", "a": "1"}),        # MutableMapping, not dict
        types.MappingProxyType({"a": "1"}),  # Mapping, not MutableMapping
        {1: "x", 2: "y"},                    # non-str keys
        {1: "x", "a": "y"},                  # unsortable keys
        [("b", 1), ("a", None)],             # list of tuples
        [("a", 1), "b"],                     # mixed list
        b"bytes",
        b"\xff\xfe",                         # invalid UTF-8 bytes
        [b"\xff", "x"],
        3 + 4j,
        frozenset({"a"}),
        range(3),
        object(),
        "ünïcödé",
        "\U0001F600 emoji",
        "%E2%82%AC already encoded",
        True,
        0.1,
        1e300,
        -0.0,
        10**30,
        -5,
    ],
    ids=repr,
)
@pytest.mark.parametrize("op", ["", "+", "#", ".", "/", ";", "?", "&", "!", "="])
@pytest.mark.parametrize("mod", ["", "*", ":2", ":-1"])
def test_odd_values(value, op, mod):
    tpl = "{" + op + "v" + mod + ",w}"
    values = {"v": value, "w": "z"}
    assert_same(lambda: orig.expand(tpl, values), lambda: fast.expand(tpl, values))
    assert_same(lambda: str(orig.partial(tpl, values)), lambda: str(fast.partial(tpl, values)))


@pytest.mark.parametrize(
    "tpl",
    ["{x:3}", "{x: 3}", "{x:+3}", "{x:-3}", "{x:1_0}", "{x:٣}", "{x:}", "{x:a}",
     "{x:99999999999999999999999}", "{x:-99999999999999999999999}",
     "{x=dflt}", "{x=}", "{x:2=dflt}", "{x*=d}", "{=x}", "{,x}", "{x,,y}", "{,}",
     "{{x}", "{x}}", "{}", "{", "}", "{x", "a{b}c{d", "{\n}", "{ä}", "{x**}"],
)
def test_parsing_edges(tpl):
    for values in ({"x": "abcdef"}, {"x": None}, {"x": ""}, {"x": 0}, {}, {"x": ["a", "b"]}):
        compare_template(tpl, values)


def test_defaults_semantics():
    for values in ({}, {"x": ""}, {"x": 0}, {"x": []}, {"x": None}, {"x": False}, {"x": "v"}):
        compare_template("{x=dflt,y}{?x=q}", values)


def test_mutating_operator_affects_template():
    ot, ft = orig.URITemplate("{a}/{b}"), fast.URITemplate("{a}/{b}")
    ot.variables[0].operator = orig.variable.Operator.form_style_query
    ft.variables[0].operator = fast.variable.Operator.form_style_query
    assert ot.expand(a="1", b="2") == ft.expand(a="1", b="2")
    assert str(ot.partial(b="2")) == str(ft.partial(b="2"))


def test_reassigning_uri():
    ot, ft = orig.URITemplate("{a}/{b}"), fast.URITemplate("{a}/{b}")
    ot.uri = "x{b}y{c}{a}"
    ft.uri = "x{b}y{c}{a}"
    assert ot.expand(a="1", b="2", c="3") == ft.expand(a="1", b="2", c="3")
    assert str(ot.partial(a="1")) == str(ft.partial(a="1"))
    assert str(ot) == str(ft) and repr(ot) == repr(ft) and hash(ot) == hash(ft)


def test_duplicate_expressions():
    compare_template("{a}{a}{/a}{a}", {"a": "1"})
    ot, ft = orig.URITemplate("{a}-{a}"), fast.URITemplate("{a}-{a}")
    ot.variables[0].operator = orig.variable.Operator.path_segment
    ft.variables[0].operator = fast.variable.Operator.path_segment
    assert ot.expand(a="x") == ft.expand(a="x")
    ot.variables[1].operator = orig.variable.Operator.fragment
    ft.variables[1].operator = fast.variable.Operator.fragment
    assert ot.expand(a="x") == ft.expand(a="x")


def test_equality_and_hashing():
    a, b = fast.URITemplate("{x}"), fast.URITemplate("{x}")
    assert a == b and not (a != b) and hash(a) == hash(b)
    assert fast.URITemplate("{x}") != fast.URITemplate("{y}")
    assert (fast.URITemplate("{x}") == "{x}") == (orig.URITemplate("{x}") == "{x}")
    assert {a: 1}[b] == 1


def test_non_str_uri():
    for bad in (1, None, b"{x}", ["{x}"]):
        assert_same(lambda: orig.URITemplate(bad), lambda: fast.URITemplate(bad))


def test_uri_variable_direct():
    for var in ["?a,b", "", "+x:3", "a=1,b=2"]:
        assert_same(lambda: str(orig.variable.URIVariable(var)), lambda: str(fast.variable.URIVariable(var)))
    ov, fv = orig.variable.URIVariable("a,b"), fast.variable.URIVariable("a,b")
    ov.parse(); fv.parse()
    assert ov.variables == fv.variables and ov.variable_names == fv.variable_names
    assert ov.expand({"a": 1}) == fv.expand({"a": 1})
    assert ov.expand(Mapping(a=1)) == fv.expand(Mapping(a=1))


def test_operator_enum_api():
    O, F = orig.variable.Operator, fast.variable.Operator
    assert [m.name for m in O] == [m.name for m in F]
    assert [m.value for m in O] == [m.value for m in F]
    for s in ["+", "#", "x", "", "!", "++"]:
        assert O.from_string(s).name == F.from_string(s).name
    for m in O:
        f = F(m.value)
        assert m._always_quote("a b/%20") == f._always_quote("a b/%20")
        assert m._only_quote_unquoted_characters("a b/%20") == f._only_quote_unquoted_characters("a b/%20")
        assert m._only_quote_unquoted_characters("a b/") == f._only_quote_unquoted_characters("a b/")


def test_orderedset_full_api():
    O, F = orig.orderedset.OrderedSet, fast.orderedset.OrderedSet
    o, f = O("hello"), F("hello")
    for op in (lambda s: s | {"z"}, lambda s: s & {"l", "o"}, lambda s: s - {"h"}, lambda s: s ^ {"h", "q"}):
        assert list(op(o)) == list(op(f))
    o.remove("h"); f.remove("h")
    assert list(o) == list(f)
    o |= ["a"]; f |= ["a"]
    assert list(o) == list(f)
    assert (o <= O("eloa")) == (f <= F("eloa"))
    assert_same(lambda: O() == 5, lambda: F() == 5)
    assert_same(lambda: hash(O()), lambda: hash(F()))
    o.clear(); f.clear()
    assert repr(o) == repr(f)
    assert_same(lambda: O().pop(), lambda: F().pop())
    s = F(["a", "b"])
    for k in list(s):
        s.discard(k)
    assert len(s) == 0


def test_subclassing():
    class T(fast.URITemplate):
        pass

    t = T("{a}")
    assert t.expand(a=1) == "1" and isinstance(t.partial(), fast.URITemplate)


def test_patch_redirects_uritemplate_imports():
    import subprocess
    import sys
    import textwrap

    code = textwrap.dedent(
        """
        import faster_uritemplate
        faster_uritemplate.patch()
        import uritemplate
        from uritemplate import expand, URITemplate
        from uritemplate.variable import Operator
        assert uritemplate is faster_uritemplate
        assert URITemplate is faster_uritemplate.URITemplate
        assert expand("{/a*}", a=[1, 2]) == "/1/2"
        assert Operator.from_string("?").value == "?"
        """
    )
    subprocess.run([sys.executable, "-c", code], check=True)

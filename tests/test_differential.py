"""Differential tests: faster_uritemplate must behave exactly like uritemplate.

Every public operation is run through both implementations with the same
inputs. Results must be identical, and when the original raises, the rewrite
must raise the same exception type.
"""

import json
import os
import typing as t

import pytest
from hypothesis import HealthCheck, given, settings
from hypothesis import strategies as st

import faster_uritemplate as fast
import uritemplate as orig

FIXTURES = os.path.join(os.path.dirname(__file__), "upstream", "fixtures")

def outcome(fn: t.Callable[[], t.Any]) -> t.Any:
    try:
        return ("ok", fn())
    except Exception as exc:  # noqa: BLE001 - we compare exception types
        return ("err", type(exc))


def assert_same(f_orig: t.Callable[[], t.Any], f_fast: t.Callable[[], t.Any]) -> None:
    a, b = outcome(f_orig), outcome(f_fast)
    assert a == b, f"original={a!r} faster={b!r}"


def compare_template(template: str, values: t.Mapping[str, t.Any]) -> None:
    o = outcome(lambda: orig.URITemplate(template))
    f = outcome(lambda: fast.URITemplate(template))
    assert o[0] == f[0], f"construct: original={o!r} faster={f!r}"
    if o[0] == "err":
        assert o[1] is f[1]
        return
    ot, ft = o[1], f[1]
    assert str(ot) == str(ft)
    assert repr(ot) == repr(ft)
    assert hash(ot) == hash(ft)
    assert list(ot.variable_names) == list(ft.variable_names)
    assert [str(v) for v in ot.variables] == [str(v) for v in ft.variables]
    assert [repr(v) for v in ot.variables] == [repr(v) for v in ft.variables]
    assert [v.variable_names for v in ot.variables] == [v.variable_names for v in ft.variables]
    assert [v.variables for v in ot.variables] == [v.variables for v in ft.variables]
    assert [v.defaults for v in ot.variables] == [v.defaults for v in ft.variables]
    assert [v.operator.value for v in ot.variables] == [v.operator.value for v in ft.variables]
    assert_same(lambda: ot.expand(values), lambda: ft.expand(values))
    assert_same(lambda: ot.expand(**values), lambda: ft.expand(**values))
    assert_same(lambda: ot.expand(), lambda: ft.expand())
    assert_same(lambda: str(ot.partial(values)), lambda: str(ft.partial(values)))
    assert_same(lambda: orig.expand(template, values), lambda: fast.expand(template, values))
    assert_same(lambda: list(orig.variables(template)), lambda: list(fast.variables(template)))
    for ov, fv in zip(ot.variables, ft.variables):
        assert_same(lambda: ov.expand(values), lambda: fv.expand(values))
        assert_same(lambda: ov.expand(None), lambda: fv.expand(None))


# --- every fixture file and section (including ones upstream never runs) ---

def _fixture_cases():
    for fname in sorted(os.listdir(FIXTURES)):
        if not fname.endswith(".json"):
            continue
        with open(os.path.join(FIXTURES, fname), encoding="utf-8") as fh:
            data = json.load(fh)
        for section, body in data.items():
            for case in body.get("testcases", []):
                yield pytest.param(case[0], body.get("variables", {}), id=f"{fname}:{section}:{case[0]}")


@pytest.mark.parametrize("template,values", list(_fixture_cases()))
def test_fixture_differential(template, values):
    compare_template(template, values)


# --- property-based fuzzing ---

OPERATORS = ["", "+", "#", ".", "/", ";", "?", "&", "=", ",", "!", "@", "|"]
NAMES = ["a", "b", "var", "list", "keys", "x", "empty", "none", "n"]

text = st.text(
    alphabet=st.one_of(
        st.sampled_from(list("abcXYZ019 -._~%/?#[]@!$&'()*+,;=:{}\"<>\\^`|")),
        st.characters(blacklist_categories=("Cs",)),
    ),
    max_size=12,
)
scalars = st.one_of(
    st.none(), text, st.integers(-10**6, 10**20), st.booleans(),
    st.floats(allow_nan=False), st.sampled_from(["", "%20", "%zz", "50%", "a%2Fb", "%E2%82%AC"]),
    st.binary(max_size=6),
)
values_st = st.one_of(
    scalars,
    st.lists(scalars, max_size=4),
    st.lists(scalars, max_size=4).map(tuple),
    st.dictionaries(text, scalars, max_size=4),
    st.lists(st.tuples(text, scalars), max_size=4),
    st.dictionaries(st.integers(0, 50), scalars, max_size=3),
)

varspec = st.builds(
    lambda name, mod, default: name + mod + default,
    st.sampled_from(NAMES),
    st.one_of(st.just(""), st.just("*"), st.integers(0, 30).map(lambda n: f":{n}"),
              st.sampled_from([":-2", ":+3", ": 4", ":1_0", ":x", ":", "**", ":3*"])),
    st.one_of(st.just(""), st.just(""), st.sampled_from(["=dflt", "=", "=a=b"])),
)
expression = st.builds(
    lambda op, specs: "{" + op + ",".join(specs) + "}",
    st.sampled_from(OPERATORS),
    st.lists(varspec, min_size=1, max_size=3),
)
literal = st.text(alphabet=st.sampled_from(list("abc/:?&=-.{} %é")), max_size=6)
template_st = st.lists(st.one_of(expression, literal), max_size=5).map("".join)
values_dict = st.dictionaries(st.sampled_from(NAMES), values_st, max_size=6)

# Override with FUZZ_EXAMPLES=<n> for longer campaigns.
FUZZ = settings(max_examples=int(os.environ.get("FUZZ_EXAMPLES", "3000")), deadline=None, suppress_health_check=list(HealthCheck))


@FUZZ
@given(template_st, values_dict)
def test_fuzz_structured(template, values):
    compare_template(template, values)


@FUZZ
@given(st.text(max_size=30), values_dict)
def test_fuzz_arbitrary_text(template, values):
    compare_template(template, values)


@FUZZ
@given(values_st, st.sampled_from([s for s in ["", "/", ":/?#[]@!$&'()*+,;=", "%", "é", "abc"]]))
def test_fuzz_quote(value, safe):
    assert_same(lambda: orig.variable.quote(value, safe), lambda: fast.variable.quote(value, safe))


@FUZZ
@given(values_st)
def test_fuzz_type_helpers(value):
    for name in ("is_list_of_tuples", "list_test", "dict_test"):
        assert_same(lambda: getattr(orig.variable, name)(value),
                    lambda: getattr(fast.variable, name)(value))


@FUZZ
@given(st.sampled_from(OPERATORS[1:]), values_st)
def test_fuzz_operator_methods(op, value):
    o, f = orig.variable.Operator(op), fast.variable.Operator(op)
    assert o.name == f.name
    assert o.reserved_characters() == f.reserved_characters()
    assert o.expansion_separator() == f.expansion_separator()
    assert o.variable_prefix() == f.variable_prefix()
    assert_same(lambda: o.quote(value), lambda: f.quote(value))


@FUZZ
@given(st.sampled_from(OPERATORS), st.sampled_from(NAMES), values_st, st.booleans(),
       st.one_of(st.none(), st.integers(-5, 30)))
def test_fuzz_private_expansions(op, name, value, explode, prefix):
    ov = orig.variable.URIVariable(op + name if op else name)
    fv = fast.variable.URIVariable(op + name if op else name)
    for meth in ("_query_expansion", "_label_path_expansion", "_semi_path_expansion", "_string_expansion"):
        assert_same(lambda: getattr(ov, meth)(name, value, explode, prefix),
                    lambda: getattr(fv, meth)(name, value, explode, prefix))


def test_orderedset_behaviour():
    o, f = orig.orderedset.OrderedSet(["b", "a", "b", "c"]), fast.orderedset.OrderedSet(["b", "a", "b", "c"])
    assert list(o) == list(f) and repr(o) == repr(f) and len(o) == len(f)
    assert list(reversed(o)) == list(reversed(f))
    o.discard("a"); f.discard("a")
    assert list(o) == list(f)
    assert o.pop() == f.pop() and o.pop(last=False) == f.pop(last=False)
    assert repr(o) == repr(f)
    for other in (["x"], [], ("q",)):
        assert (orig.orderedset.OrderedSet(["x"]) == other) == (fast.orderedset.OrderedSet(["x"]) == other)
    import collections.abc
    assert isinstance(f, collections.abc.MutableSet)
    assert (f | {"z"}) == (o | {"z"})

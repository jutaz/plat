# Copyright (c) 2026, ezdxf contributors
# License: MIT License
"""Parity: upstream test_144_roundtrip_xrecord (`RoundtripXRecord`).

The op-script cases and the oracle session live in `test_xdata_api_parity`
(`RT_CASES`, `_rt_session`) because the Rust port (`dxf_entity::xdata_api`,
`r_*` ops) shares the XData tag model with the `xdata_runner` binary.
"""

from __future__ import annotations

from ._bridge import assert_parity
from .test_xdata_api_parity import BIN, PKG, RT_CASES, _cases, _rt_session


def test_144_roundtrip_xrecord(tmp_path):
    assert RT_CASES
    assert_parity(_cases(RT_CASES), _rt_session, tmp_path, PKG, BIN)

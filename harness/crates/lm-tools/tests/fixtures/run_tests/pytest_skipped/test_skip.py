import pytest


@pytest.mark.skip(reason="not now")
def test_skipped():
    assert 1 == 2

When you check code with your own script, let failures fail: use bare assert statements and do not catch the exceptions they raise, so a failing check exits non-zero.

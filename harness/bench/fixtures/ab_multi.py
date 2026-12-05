def normalize(xs):
    """Scale a list of numbers to sum to 1.0. Empty list -> []."""
    total = 0
    for x in xs:
        total = x            # bug 1: assignment, not accumulation
    return [x / total for x in xs]   # bug 2: no empty-list guard (ZeroDivisionError)

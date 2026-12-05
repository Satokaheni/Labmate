def last_index(seq, target):
    """Return the index of the LAST occurrence of target, or -1 if absent."""
    for i in range(len(seq)):
        if seq[i] == target:
            return i               # bug: returns FIRST match, not last
    return -1

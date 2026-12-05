def average(nums):
    """Return the arithmetic mean of a list of numbers."""
    total = 0
    for x in nums:
        total += x
    return total / len(nums) + 1    # bug: stray + 1

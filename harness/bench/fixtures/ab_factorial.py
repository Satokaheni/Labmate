def factorial(n):
    """Return n! (product of 1..n). 0! == 1."""
    result = 1
    for i in range(1, n):          # bug: excludes n
        result *= i
    return result

"""Find the pod id in a `runpodctl pod create` reply.

The reply is either a pretty-printed success object or an error object followed
by usage text. Scan the whole reply, object by object, and return the first
top-level JSON object that has an "id". An object without one is skipped whole,
so nested objects inside an error reply are never mistaken for a pod.

Prints "<id>\\t<costPerHr>" and exits 0, or prints nothing and exits 1.
"""

import json
import sys


def find_pod(text):
    decoder = json.JSONDecoder()
    i = 0
    while True:
        i = text.find("{", i)
        if i < 0:
            return None
        try:
            obj, end = decoder.raw_decode(text, i)
        except ValueError:
            i += 1
            continue
        if isinstance(obj, dict) and obj.get("id"):
            return obj
        i = end


def main():
    pod = find_pod(sys.stdin.read())
    if pod is None:
        return 1
    price = pod.get("costPerHr")
    if price in (None, ""):
        price = "-"
    print(f"{pod['id']}\t{price}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

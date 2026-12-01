import sys, re
path, out, choices = sys.argv[1], sys.argv[2], sys.argv[3].split(",")
lines = open(path).read().split("\n")
result, index, state, ours, theirs = [], 0, None, [], []
for line in lines:
    if line.startswith("<<<<<<< "):
        state, ours, theirs = "ours", [], []
        continue
    if line == "=======" and state == "ours":
        state = "theirs"
        continue
    if line.startswith(">>>>>>> ") and state == "theirs":
        choice = choices[index]
        index += 1
        if choice == "ours":
            result.extend(ours)
        elif choice == "theirs":
            result.extend(theirs)
        elif choice == "both":
            result.extend(ours + theirs)
        elif choice == "theirs+ours":
            result.extend(theirs + ours)
        else:
            raise SystemExit(f"bad choice {choice}")
        state = None
        continue
    if state == "ours":
        ours.append(line)
    elif state == "theirs":
        theirs.append(line)
    else:
        result.append(line)
assert index == len(choices), (index, len(choices))
open(out, "w").write("\n".join(result))
print("resolved", out, index)

// Adapted from OpenStriker harness.py, assignment.txt and supervisor.py.
// See LICENSE.OpenStriker. All process and filesystem I/O stays in run.py.
#include <iostream>
#include <string>

using std::string;

// The bridge sends NUL-delimited UTF-8 fields. Actions carry an exact byte
// length so a multiline question or handoff can never inject another action.
static bool read_field(string &s) {
    return bool(std::getline(std::cin, s, '\0')) && !std::cin.eof();
}

static void action(const string &name, int round, const string &prompt = {}) {
    std::cout << name << ' ' << round << ' ' << prompt.size() << '\n'
              << prompt << std::flush;
}

int main() {
    int round, limit, verify;
    if (!(std::cin >> round >> limit >> verify) || std::cin.get() != '\n' ||
        round < 0 || limit < 1 || limit > 99999999 || (verify != 0 && verify != 1))
        return 2;
    string question, status, handoff;
    if (!read_field(question) || question.empty()) return 2;
    for (;;) {
        if (!read_field(status) || !read_field(handoff)) return 2;
        if (round == 0) {
            if (status != "start") return 2;
            handoff = "First round.";
        } else if (status == "blocked") {
            action("blocked", round);
            return 0;
        } else if (status == "candidate") {
            // Always recheck on restart. A previous receipt can outlive its inputs.
            if (!verify) {
                action("pending", round);
                return 0;
            }
            action("verify", round);
            string result, feedback;
            if (!read_field(result) || !read_field(feedback)) return 2;
            if (result == "passed") {
                action("checked", round);
                return 0;
            }
            if (result != "failed") return 2;
            if (round >= limit) {
                action("rejected", round);
                return 0;
            }
            handoff = "Previous candidate failed verification:\n" + feedback +
                      "\n\nPrior handoff: " + handoff;
        } else if (status != "continue") {
            return 2;
        }
        if (round >= limit) {
            action("limit", round);
            return 0;
        }
        ++round;
        action("ask", round, "Research question: " + question + "\nRound " +
               std::to_string(round) + ". Previous handoff: " + handoff + R"(
Inspect prior artifacts before repeating work. Cite what you actually checked.
Test one falsifiable materials hypothesis offline. Preserve failures and abstentions.
Record the reference, split, units, uncertainty and a replayable counterexample.
Distinguish computations, intermediate lemmas and complete proofs.
Do not dispatch compute, promote results, publish or change the ledger.
Return one JSON object with status (continue, candidate, blocked) and handoff
(up to 4000 characters with scope, evidence paths, limitations and next test).
Candidate means ready for independent checking. Blocked means outside help is essential.
)");
    }
}

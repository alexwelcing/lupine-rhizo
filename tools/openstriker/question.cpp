// Materials adaptation of OpenStriker init_problem and freeze_inputs (LICENSE.OpenStriker).
#include <ftl/sha256.h>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <map>
#include <sstream>
#include <stdexcept>
#include <string>

namespace fs = std::filesystem;
using std::string;
using Bundle = std::map<string, string>;

string read_file(const fs::path& path) {
    std::ifstream input(path, std::ios::binary);
    std::ostringstream bytes;
    if (!input || !(bytes << input.rdbuf())) throw std::runtime_error("Cannot read " + path.string());
    return bytes.str();
}

// Check the expected source shape only. Kernel verification is a separate gate.
string inspect_chain(const string& chain, Bundle& bundle) {
    const string n = chain.substr(1);
    if (chain[0] != 'C' || n.empty() || n.size() > 2 || n.find_first_not_of("0123456789") != string::npos)
        throw std::runtime_error("Invalid chain ID");
    const string name = "Chain" + (n.size() == 1 ? "0" + n : n) + ".lean";
    const string path = "lean-spec/OpenDistillationFactory/DiscoveryChains/" + name;
    bundle[name] = read_file(path);
    const auto& source = bundle.at(name);
    const string marker = "_gate_blocks_clearance contract.gates .";
    const auto pos = source.find(marker);
    if (!source.contains("id := .chain" + n + "\n") || !source.contains("id := .z" + n + "\n") ||
        !source.contains("theorem gate_clearance : ¬ Clears contract.gates := by\n") || pos == string::npos)
        throw std::runtime_error("Review changed contract in " + path);
    const auto start = pos + marker.size();
    const auto end = source.find(" rfl\n", start);
    if (end == string::npos || end > source.find('\n', start))
        throw std::runtime_error("Missing gate witness in " + path);
    return "\n" + chain + " → " + path + " (sha256:" + ftl::sha256_hex(source) + ")\n" +
           "gate_clearance says the chain does not clear every gate. The witness is " + source.substr(start, end - start) + ".\n" +
           (source.contains("native_decide") ? "OpenStriker release blocked by native_decide.\n" : "");
}

int main(int argc, char** argv) try {
    if (argc < 4) throw std::runtime_error("Use materials.py to supply validated inputs");
    const fs::path dest(argv[2]);
    Bundle files;
    std::ostringstream question;
    question << "Which measurement could falsify an accuracy claim for "
             << std::cin.rdbuf() << "\n";
    if (!question) throw std::runtime_error("Missing research question context");
    for (int i = 3; i < argc; ++i) question << inspect_chain(argv[i], files);
    question << R"(
Choose one chain. Propose one held-out comparison and a counterexample.
Specify model, reference, split, units, uncertainty and a failure criterion.
Stop if the reference convention differs or if the holdout leaked into training.
If essential evidence is absent, report blocked. Preserve failures and abstentions.
Treat Lean declarations as source references only. Require independent replay.
Do not execute experiments, change the ledger, promote results or publish.
)";
    files["question.txt"] = question.str();
    string manifest;
    for (const auto& [name, content] : files)
        manifest += ftl::sha256_hex(content) + "  " + name + "\n";
    files["SHA256SUMS"] = manifest;

    const auto mode = fs::perms::owner_read | fs::perms::group_read | fs::perms::others_read;
    if (string(argv[1]) == "freeze") {
        if (!fs::create_directory(dest)) throw std::runtime_error("Refusing to overwrite an existing bundle");
        for (const auto& [name, content] : files) {
            std::ofstream out(dest / name, std::ios::binary);
            out.exceptions(std::ios::badbit | std::ios::failbit);
            out << content;
            out.close();
            fs::permissions(dest / name, mode);
        }
    } else if (string(argv[1]) != "verify") throw std::runtime_error("Unknown mode");

    // Rebuild from the trusted checkout. Never follow paths from a supplied manifest.
    for (const auto& entry : fs::directory_iterator(dest))
        if (!files.contains(entry.path().filename().string())) throw std::runtime_error("Unlisted input");
    for (const auto& [name, expected] : files) {
        const auto path = dest / name;
        const auto status = fs::symlink_status(path);
        if (!fs::is_regular_file(status) || status.permissions() != mode ||
            fs::file_size(path) != expected.size() || read_file(path) != expected)
            throw std::runtime_error("Frozen input mismatch for " + name);
    }
    std::cout << "Verified " << (dest / "question.txt").string() << "\n";
    return 0;
} catch (const std::exception& e) {
    std::cerr << e.what() << "\n";
    return 1;
}

// Minimal zero-dependency C++17 JSON-Lines Bot Starter for Tank Trouble Pure-4399 SDK v1.
// Compile: g++ -O3 -std=c++17 templates/cpp/starter_bot.cpp -o my_cpp_bot.exe
// Run    : ./bin/tank_arena.exe --bot "cmd:./my_cpp_bot.exe" --bot laika --rounds 5

#include <iostream>
#include <string>

int main() {
    std::ios::sync_with_stdio(false);
    std::cin.tie(nullptr);

    std::string line;
    bool prev_fire = false;
    int tick_count = 0;

    while (std::getline(std::cin, line)) {
        if (line.empty()) continue;
        if (line.find("\"type\":\"end\"") != std::string::npos ||
            line.find("\"type\": \"end\"") != std::string::npos) {
            break;
        }
        // Replace with your JSON parser (e.g. nlohmann/json or simdjson) + AI logic!
        bool fire = (!prev_fire) && (tick_count % 25 == 0);
        prev_fire = fire;
        tick_count++;

        std::cout << "{\"forward\":true,\"backward\":false,\"left\":false,\"right\":true,"
                  << "\"fire\":" << (fire ? "true" : "false")
                  << ",\"thought\":\"C++ demo\"}\n"
                  << std::flush;
    }
    return 0;
}

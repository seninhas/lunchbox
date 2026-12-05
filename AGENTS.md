# Shared Agent Room Crew Configuration (Windows 11 — Cloud + Local Qwen 4)

This project runs a 4-part agent crew inside **Lunchbox** on Windows 11 (Ryzen 7 9800X3D · RTX 5070 Ti 16GB · 32GB DDR5 — **Zero OpenAI / Codex**):

1. **Lead (`@claude` — Claude Code):**
   - Owns task planning, architecture, structured handoff briefings, critical edits, and final test verification.
   - Note: On Windows with Git for Windows installed, Claude Code's Bash tool runs inside **Git Bash (`bash.exe`)**. Use POSIX syntax in Bash calls, or the PowerShell tool / `pwsh -NoProfile -Command "..."` for Windows-specific cmdlets.

2. **Deep Reasoning & Repo-Scale Refactors (`@agy` — Direct Gemini 4 Neon via Antigravity CLI):**
   - Pin directly to **`gemini-4-neon`** (`-medium` / `-high` / `-xhigh`) for deep cross-file reasoning and web grounding.
   - Do **not** switch `agy` into `Orchestrator (Neon)` mode inside Lunchbox rooms (Lunchbox already orchestrates handoffs).

3. **Live X / Ecosystem Research & Fast Diffs (`@grok` — Grok Build):**
   - Owns real-time X developer search, SDK/library verification, parallel codebase scouting, and rapid second-opinion patches (`XAI_API_KEY` supported alongside browser login).

4. **Local Zero-Cost Failover & Private Coding (`llama.cpp` `qwen4-35b-a3b`):**
   - Runs locally on the RTX 5070 Ti (`http://127.0.0.1:8080/v1`), started with `Start-Qwen4Server.ps1 -Preset <name>`.
   - Connect via Lunchbox's **`llama.cpp` Local Model** slot for automatic quota failover (`qwen` CLI is also configured on `:8080/v1`).

# Lunchbox Setup Guide for Intensive Project: Converting Unified Memory to Traditional VRAM + RAM Architecture

This guide is designed to be fed to a local LLM (or used manually) so it can install and configure Lunchbox for a deep technical project on memory architectures.

## Project Goal
Intensive research and design project on converting (or mapping / emulating) unified memory architectures (Apple Silicon, AMD Strix Halo / Ryzen AI Max+, NVIDIA GB10-style shared pools, etc.) into a more traditional discrete architecture of dedicated VRAM + system RAM.

Possible outputs include:
- Technical analysis of mechanisms, bandwidth, coherence, and the PCIe offload cliff
- Performance implications for local LLM inference
- Concrete proposals (software abstractions, hybrid designs, memory managers)
- Comparisons, diagrams, or small prototypes/simulations

## What Lunchbox Is
Lunchbox is a free desktop app (Windows, macOS, Linux) that runs multiple AI agents together in one shared “room” (chat + folder). It drives the official CLIs of Claude Code, Codex, Grok Build, Antigravity (Gemini), and others using the accounts/plans you already have. Agents share context, hand off work with briefs, and continue across usage limits. Everything runs locally on your machine.

Official site: https://mylunchbox.dev  
GitHub: https://github.com/noah-thing/lunchbox

## Recommended Crew for This Project

| Role | Agent | Best For | Notes |
|------|--------|----------|-------|
| **Lead / Planner / Synthesizer** | Claude Code | Deep reasoning, structuring arguments, writing technical docs, coordinating | Preferred lead |
| **Research & Live Signals** | Grok Build | Recent X/web discussion, community takes, latest numbers | Strong for current hardware/AI memory discourse |
| **Long-context & Analysis** | Antigravity (Gemini) | Long documents, structured comparisons, synthesis | Good secondary analyst |
| **Coding / Diagrams / Prototypes** (optional) | Codex | Simulations, memory models, diagrams, runnable code, tests | Add if you want concrete implementations |
| Local models (optional) | Ollama / LM Studio / llama.cpp | Offline or private work | Only if needed |

## Installation & Initial Setup (for the local LLM to execute)

1. **Download and install Lunchbox**
   - Go to https://mylunchbox.dev and download the installer for your OS (or from GitHub releases: https://github.com/noah-thing/lunchbox-releases/releases).
   - Install it. The app updates itself after the first install.

2. **Install and log in the required CLIs** (run these in a terminal if not already present):

   ```bash
   # Claude Code
   npm install -g @anthropic-ai/claude-code
   claude   # then follow login

   # Codex (OpenAI)
   npm install -g @openai/codex
   codex login

   # Grok Build (xAI)
   # Follow https://docs.x.ai or the CLI install instructions, then:
   grok login

   # Antigravity (Gemini)
   curl -fsSL https://antigravity.google/cli/install.sh | bash
   # Then provide a Gemini API key in the Lunchbox Agents page
   ```

3. **First launch**
   - Open Lunchbox. It should detect installed agents.
   - Go to the Agents page and confirm logins / add any API keys if needed.
   - (Optional) Turn off anonymous telemetry in Settings if desired.

4. **Create the project room**
   - Start a new room.
   - Choose or create a dedicated project folder (recommended location: something like `Documents/Lunchbox/unified-to-discrete-memory` or a custom path).
   - Set Claude Code as the main/lead agent.

## Recommended Project Workflow

### Phase 1: Kickoff & Definition (Claude as lead)
Start in **Plan** mode and give a clear brief, for example:

> Intensive research project: how to convert or map unified memory architectures (Apple Silicon, AMD Strix Halo, NVIDIA GB10-style shared pools) into a more traditional discrete VRAM + system RAM model. Cover technical mechanisms, performance implications for AI inference, possible software/hardware approaches, trade-offs, and concrete proposals. Use Grok for recent discussion and Gemini for long-document analysis. Keep all notes and sources in this folder. First, produce a clear project plan, success criteria, and a definition of what “conversion” means in this context.

### Phase 2: Parallel Research
- Ask Grok to gather recent X/web discussion, papers, benchmarks, and community experiments on unified vs discrete memory for local LLMs.
- Ask Gemini/Antigravity to analyze technical docs, whitepapers, or long articles on bandwidth, coherence, data movement costs, and the PCIe offload cliff.
- Have Claude synthesize findings and identify gaps.

### Phase 3: Deep Technical Design
Claude leads. Use explicit handoffs, e.g.:
- `@grok: find current numbers on Strix Halo vs RTX 50-series bandwidth, capacity behavior, and real-world LLM offload performance.`
- `@gemini: structure a comparison table of coherence models and data movement costs.`

### Phase 4: Proposals / Modeling / Prototypes
Generate design sketches, pseudo-code for a memory manager that emulates traditional separation on unified hardware, performance models, or a short technical report. Use Codex for any runnable code or diagrams.

### Phase 5: Review Loops
Use side-by-side mode or handoffs for critique and refinement.

## Key Lunchbox Features to Use

- **Lead agent + handoffs with briefs**: One agent (Claude) plans and brings others in with clear context.
- **Modes**:
  - Plan → early outlining and definition
  - Ask → exploration
  - Auto → implementation and structured generation
- **Side-by-side**: Send the same question to multiple agents and compare answers.
- **Expert mode**: Useful when generating design documents, structured outputs, or visuals.
- **Shared folder**: Keep notes, sources, diagrams, and code in the room’s folder so later turns can reference them.
- **Usage pool view**: Monitor 5-hour and weekly limits; Lunchbox automatically continues the task with another agent when one hits a limit.
- **Checkpoints**: Save folder state when needed.
- **Exports**: Export the room as Markdown or HTML replay when finished.

## Practical Tips for Intensive Work

- Start with a tight definition of the goal so agents stay focused.
- Prefer short, specific handoffs with briefs over one giant prompt.
- Keep key facts, numbers, and sources in files inside the shared folder.
- Watch the usage pool; leverage automatic handoffs across limits.
- Use the Library / playbooks if any research-oriented ones are available, or create a simple custom pack with your project constraints.
- Prefer Claude as the persistent lead for consistency.

## Example Initial Prompts You Can Adapt

**Kickoff:**
> Create a detailed project plan for converting unified memory into a traditional VRAM + RAM architecture. Define scope, key technical questions, phases, and deliverables. Then begin literature and technical analysis using the other agents.

**Research handoff example:**
> @grok: Search for the latest discussions and benchmarks on unified memory (Apple, AMD Strix Halo, NVIDIA GB10) versus discrete VRAM for local LLM inference. Summarize key findings with sources.

**Synthesis request:**
> Synthesize all current findings into a structured technical comparison of unified vs discrete memory architectures, focusing on bandwidth, capacity, data movement, and implications for large model inference.

---

**Instructions for the local LLM reading this file:**
1. Help the user install Lunchbox and the required CLIs if they are not already present.
2. Guide creation of a new room with a dedicated project folder.
3. Set Claude Code as the lead agent.
4. Offer to paste or adapt the kickoff prompt above into the room.
5. Confirm the recommended crew is available and logged in.
6. Proceed according to the phases outlined.

This file is self-contained for setting up and running the project in Lunchbox.

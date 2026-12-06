You are the lead on the Warframe companion in this repo (~/src/tennoscope-planner, branch feat/planner). Read AGENTS.md, docs/companion/requirements.md and docs/companion/review-notes.md completely before doing anything. They are the spec and the rules; this prompt only sets the order of work.

Your job is to coordinate, not to write the code yourself. Split the work into subagents, give each one a narrow brief (feature, files, acceptance criteria from the spec, which checks must pass), review what comes back, and merge it. Before you spawn a subagent that writes code, create its worktree: `git worktree add ~/src/tennoscope-wt/<branch> -b <branch> feat/planner`. Tell it to work only there. Subagents that only read can share this checkout.

Where the spec has open decisions, use the recommended answers in review-notes.md and record that in STATUS.md. Stop and ask me only for a decision that changes scope or touches account safety.

Run these waves in order. Within a wave, run the subagents in parallel.

Wave 0: settle the unknowns. Read-only; each returns findings with evidence, and nothing is committed except STATUS.md:
- the *(verify)* items in F1/F2: does ExportRecipes carry credits and build time, what are the inventory field names for MR, standing, star chart, intrinsics and Helminth (from TennoScope's decoder and docs/research, not by calling the live endpoint), the WFCD licence, and whether the non-drop source list is complete.
- the F9 spike: can TennoScope's Tauri overlay be a click-through, always-on-top, non-focus surface on Hyprland (wlroots), natively or through XWayland? Answer from the code and docs. Don't launch anything against the game.
- the F15 lag: read refresh_inventory and the memory reader, and explain from the code why a mid-mission refresh could stall the game. Don't run it.
- port map: go through ~/src/tennoscope-navid/planner (read-only) and list, per spec feature, which Python functions and fixtures are its reference behaviour.

Wave 1: Phase A. F1 item graph, F2 account model (the parts that need no upstream decision; each new field nullable), F3 planner state. One subagent each, in parallel. F2 changes the schema, so stack it on #36's v6 and include migration tests.

Wave 2: Phase B. F4 completion engine and F5 relic planner in parallel once F1 is merged; F6 source planner once F1 and F2 are merged; F7 planner tab last. Each ports its reference behaviour, with parity tests built from the Python fixtures.

After each subagent returns, review its diff against the spec and AGENTS.md before merging. Run the four checks yourself on feat/planner after every merge. Send failures back to the same subagent. Never merge red.

Stop after wave 2. Do not start Phase C (worldstate, overlay), D or E. Finish by updating docs/companion/STATUS.md and writing a short report: what was merged, what the checks say, the wave 0 answers, and what you need from me before Phase C.

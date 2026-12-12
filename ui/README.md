# The web ui

The browser side of rmfakecloud: React, built with Vite into `dist/`, which the server embeds into its program when
it is compiled. `pnpm dev` runs it on port 3001 and passes `/ui/api` to a server on port 3000; `../dev.sh` starts
both. [docs/BUILDING.md](../docs/BUILDING.md) has the commands.

### Improved

- The tablet checks the proxy's address, a setting's name and a triple-tap file's sum before it takes its
  lock.
- A Vellum action now runs whole in its own unit on the tablet, with time and memory limits. That covers the run, the
  check, taking it back and starting the interface again. An action cut off before it ended is taken back by the
  next one first. A take back that fails is said on the package manager's page. A Vellum action never starts the
  interface a 5th time in 10 minutes. The server runs Vellum's writing actions from dispatcher 63 only. Dispatcher
  63: **Link again**.

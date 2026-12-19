### New

- The server says whether now is a good time for changes on a tablet (`GET /ui/api/tablets/<device>/readiness`): what
  runs on it, whether it answers, its battery, the interface's starts in the last 10 minutes of this boot, and one
  plain sentence. It reads the tablet at most every 20 seconds with the dispatcher's new `facts` line, which reads
  only and takes no lock.

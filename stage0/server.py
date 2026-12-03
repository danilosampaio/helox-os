"""Serves the stage-0 test pages to the Redox guest (http://10.0.2.2:8765/) and logs what they report back."""
import json, sys, time
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer

class Handler(SimpleHTTPRequestHandler):
    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        with open("reports.jsonl", "a") as out:
            out.write(json.dumps({"at": time.strftime("%H:%M:%S"), "ua": self.headers.get("User-Agent"), "data": json.loads(body or b"{}")}) + "\n")
        self.send_response(204); self.end_headers()
    def log_message(self, fmt, *args):
        sys.stderr.write("%s %s\n" % (time.strftime("%H:%M:%S"), fmt % args))

ThreadingHTTPServer(("0.0.0.0", 8765), Handler).serve_forever()

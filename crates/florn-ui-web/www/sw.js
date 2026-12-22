// The service worker (RFC 005 rules 33 and 35): after one visit the application, its scripts,
// the Host module, the shell and whatever it fetched (the labs' scenarios and modules) are
// served from the cache, with the isolation headers and the policy on every cached response.
// florn's own code, nothing from another origin. The cache is named by the version: a released
// version lives at its own path and never updates itself under a person.
"use strict";
const CACHE = "florn-0.4";
// The files the application cannot start without are cached on install, the shell's and the Host's
// WebAssembly with them: the page and its worker fetch those before this worker controls them on a
// first visit, so a cache that waited for a second fetch would leave an application visited once unable
// to start offline (PR-55). What a page fetches later (the labs' scenarios and modules) is cached as it
// is fetched.
const FILES = ["./", "./index.html", "./florn_shell_bg.wasm", "./florn_host.wasm", "./shell.css", "./app.js", "./florn_shell.js", "./worker.js", "./display.js", "./guard.js", "./labs.txt", "./palette.txt", "./kit.html", "./page.css", "./main.js", "./manifest.webmanifest", "./icon-192.png", "./icon-512.png"];
const HEADERS = {
  "Cross-Origin-Opener-Policy": "same-origin",
  "Cross-Origin-Embedder-Policy": "require-corp",
  "Content-Security-Policy":
    "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; style-src 'self'; img-src 'self'",
};

function withHeaders(response) {
  const headers = new Headers(response.headers);
  for (const [k, v] of Object.entries(HEADERS)) headers.set(k, v);
  return new Response(response.body, { status: response.status, statusText: response.statusText, headers });
}

self.addEventListener("install", (e) => {
  // All at once and atomically; should one file be missing, the rest one by one, so that a
  // host with a file missing still serves what it has.
  e.waitUntil(
    caches
      .open(CACHE)
      .then((c) =>
        c.addAll(FILES).catch(async (err) => {
          console.warn("cache:", err);
          for (const f of FILES) {
            try {
              await c.add(f);
            } catch (e2) {
              console.warn("cache:", f, e2);
            }
          }
        })
      )
      .then(() => self.skipWaiting())
  );
});

self.addEventListener("activate", (e) => {
  e.waitUntil(self.clients.claim());
});

self.addEventListener("fetch", (e) => {
  if (e.request.method !== "GET" || new URL(e.request.url).origin !== self.location.origin) return;
  e.respondWith(
    (async () => {
      let cache = null;
      try {
        cache = await caches.open(CACHE);
        const cached = await cache.match(e.request, { ignoreSearch: true });
        if (cached) return withHeaders(cached);
      } catch (err) {
        console.warn("cache:", err);
      }
      const response = await fetch(e.request);
      // Stored as it streams to the page, not awaited by the answer (WebKit answers the page first),
      // but kept alive by the event: a worker that is let go the moment the page closes would leave
      // the large WebAssembly files half stored, and an application visited once would not start
      // offline (PR-55: the browser kit's offline start after a short visit).
      if (cache && response.ok) e.waitUntil(cache.put(e.request, response.clone()).catch((err) => console.warn("cache:", err)));
      return response;
    })()
  );
});

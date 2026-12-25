// The Mundivar interpreter in the page: the Rust runtime compiled to
// WebAssembly (crates/mundivar-web), run in a worker so that a program that
// never ends can be stopped. mundivar-wasm.js carries the module as base64, so
// the site also works opened straight from disk.
//
//   MundivarEngine.call(op, source, seed) -> Promise of the JSON answer
//   ops: 0 run, 1 check, 2 format, 3 doc (see crates/mundivar-web/src/lib.rs)
(function () {
  "use strict";
  var LIMIT_MS = 5000;
  var WORKER = [
    "var inst;",
    "function bytesOf(b64){var s=atob(b64),u=new Uint8Array(s.length);for(var i=0;i<s.length;i++)u[i]=s.charCodeAt(i);return u;}",
    "onmessage=function(e){var d=e.data;",
    " if(d.wasm){WebAssembly.instantiate(bytesOf(d.wasm),{mundivar_host:{mundivar_host_now_seconds:function(){return Date.now()/1000;}}})",
    "  .then(function(r){inst=r.instance;postMessage({ready:true});},function(err){postMessage({ready:false,error:String(err)});});return;}",
    " var x=inst.exports,t0=performance.now();",
    " try{var enc=new TextEncoder().encode(d.src),p=x.mundivar_alloc(enc.length);",
    "  new Uint8Array(x.memory.buffer,p,enc.length).set(enc);",
    "  var r=x.mundivar_call(d.op,p,enc.length,BigInt(d.seed)),n=x.mundivar_answer_len();",
    "  var text=new TextDecoder().decode(new Uint8Array(x.memory.buffer,r,n).slice());",
    "  x.mundivar_free(p,enc.length);",
    "  postMessage({id:d.id,answer:JSON.parse(text),ms:performance.now()-t0});",
    " }catch(err){postMessage({id:d.id,crash:String(err),ms:performance.now()-t0});}",
    "};"
  ].join("\n");

  var worker = null, ready = null, waiting = {}, nextId = 1, queue = Promise.resolve();

  function wasmSource() {
    if (window.MUNDIVAR_WASM) return Promise.resolve(window.MUNDIVAR_WASM);
    return new Promise(function (ok, fail) {
      var s = document.createElement("script");
      s.src = "mundivar-wasm.js";
      s.onload = function () { ok(window.MUNDIVAR_WASM); };
      s.onerror = function () { fail(new Error("mundivar-wasm.js could not be loaded")); };
      document.head.appendChild(s);
    });
  }

  function start() {
    if (ready) return ready;
    ready = wasmSource().then(function (b64) {
      return new Promise(function (ok, fail) {
        worker = new Worker(URL.createObjectURL(new Blob([WORKER], { type: "text/javascript" })));
        worker.onmessage = function (e) {
          var d = e.data;
          if ("ready" in d) { d.ready ? ok() : fail(new Error(d.error)); return; }
          var w = waiting[d.id];
          if (!w) return;
          delete waiting[d.id];
          clearTimeout(w.timer);
          if (d.crash) {
            restart();
            w.ok({ crash: d.crash, ms: d.ms });
          } else {
            d.answer.ms = d.ms;
            w.ok(d.answer);
          }
        };
        worker.onerror = function (e) { fail(new Error(e.message || "the worker failed")); };
        worker.postMessage({ wasm: b64 });
      });
    });
    ready.catch(function () { ready = null; });
    return ready;
  }

  // A stopped or crashed worker is replaced; the next call starts afresh.
  function restart() {
    if (worker) worker.terminate();
    worker = null;
    ready = null;
  }

  function call(op, src, seed) {
    // one request at a time, in order
    var p = queue.then(function () {
      return start().then(function () {
        return new Promise(function (ok) {
          var id = nextId++;
          var timer = setTimeout(function () {
            delete waiting[id];
            restart();
            ok({ stopped: true, ms: LIMIT_MS });
          }, LIMIT_MS);
          waiting[id] = { ok: ok, timer: timer };
          worker.postMessage({ id: id, op: op, src: src, seed: seed || 0 });
        });
      });
    });
    queue = p.catch(function () {});
    return p;
  }

  window.MundivarEngine = { call: call, load: start, LIMIT_MS: LIMIT_MS, RUN: 0, CHECK: 1, FORMAT: 2, DOC: 3 };
})();

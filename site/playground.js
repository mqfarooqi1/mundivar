// The playground page: an editor over the WebAssembly interpreter (engine.js).
(function () {
  "use strict";
  var E = window.MundivarEngine;
  var $ = function (id) { return document.getElementById(id); };
  var src = $("src"), hl = $("hl"), gutter = $("gutter"), state = $("state");
  var examples = window.MUNDIVAR_EXAMPLES || [];
  var esc = function (s) { return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;"); };
  var marks = {};          // line -> "bad" | "warn"
  var lastCheck = null;
  var DRAFT = "mundivar-playground-draft";

  // ---- editor ------------------------------------------------------------
  function paint() {
    hl.innerHTML = window.mundivarHighlight(src.value) + "\n";
    var n = src.value.split("\n").length, rows = [];
    for (var i = 1; i <= n; i++) rows.push(marks[i] ? '<span class="' + marks[i] + '">' + i + "</span>" : String(i));
    gutter.innerHTML = rows.join("\n");
    sync();
  }
  function sync() {
    hl.scrollTop = src.scrollTop;
    hl.scrollLeft = src.scrollLeft;
    gutter.scrollTop = src.scrollTop;
  }
  function insert(text) {
    // keeps the browser's undo history where it can
    if (!document.execCommand || !document.execCommand("insertText", false, text)) {
      src.setRangeText(text, src.selectionStart, src.selectionEnd, "end");
    }
  }
  function setSource(text) {
    src.focus();
    src.select();
    insert(text);
    src.setSelectionRange(0, 0);
    src.scrollTop = 0;
    changed();
  }
  src.addEventListener("scroll", sync);
  src.addEventListener("keydown", function (e) {
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); run(); return; }
    if (e.key === "Tab" && !e.shiftKey && !e.ctrlKey) { e.preventDefault(); insert("    "); return; }
    if (e.key === "Enter" && !e.shiftKey) {
      // keep the indentation; indent once more after a line ending in ':'
      var before = src.value.slice(0, src.selectionStart);
      var line = before.slice(before.lastIndexOf("\n") + 1);
      var indent = line.match(/^[ ]*/)[0] + (/:\s*$/.test(line) ? "    " : "");
      e.preventDefault();
      insert("\n" + indent);
    }
  });

  var timer = null;
  function changed() {
    paint();
    try { localStorage.setItem(DRAFT, src.value); } catch (err) { /* private mode */ }
    clearTimeout(timer);
    timer = setTimeout(check, 250);
  }
  src.addEventListener("input", changed);

  // ---- tabs --------------------------------------------------------------
  var tabs = Array.prototype.slice.call(document.querySelectorAll('[role="tab"]'));
  function show(id) {
    tabs.forEach(function (t) {
      var on = t.id === id;
      t.setAttribute("aria-selected", on ? "true" : "false");
      $(t.getAttribute("aria-controls")).hidden = !on;
    });
    if (id === "t-doc") documentIt();
  }
  tabs.forEach(function (t, i) {
    t.addEventListener("click", function () { show(t.id); });
    t.addEventListener("keydown", function (e) {
      var d = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
      if (d) { var n = tabs[(i + d + tabs.length) % tabs.length]; n.focus(); show(n.id); }
    });
  });

  // ---- engine calls ------------------------------------------------------
  function seed() { return parseInt($("seed").value, 10) || 0; }
  function failed(a) {
    if (a.stopped) return "Stopped after " + E.LIMIT_MS / 1000 + " s, before Mundivar's own limit of 10,000,000 steps. A loop that never ends?";
    if (a.crash) return "The interpreter stopped unexpectedly: " + a.crash + ". Please report the program that caused it.";
    return null;
  }

  function check() {
    var text = src.value;
    return E.call(E.CHECK, text, 0).then(function (a) {
      if (text !== src.value) return;           // typed on since
      lastCheck = a;
      marks = {};
      var list = $("v-problems"), types = $("v-types");
      var why = failed(a);
      if (why) { list.innerHTML = '<p class="empty">' + esc(why) + "</p>"; paint(); return; }
      var ds = a.diagnostics || [];
      ds.forEach(function (d) { if (d.line) marks[d.line] = d.warning && marks[d.line] !== "bad" ? "warn" : "bad"; });
      var count = $("n-problems");
      count.textContent = ds.length ? " " + ds.length : "";
      count.className = "count" + (ds.some(function (d) { return !d.warning; }) ? " bad" : "");
      list.innerHTML = ds.length ? "" : '<p class="empty">No problems found by <code>mundivar check</code>.</p>';
      if (ds.length) {
        var ul = document.createElement("ul");
        ul.className = "problems";
        ds.forEach(function (d) {
          var li = document.createElement("li");
          li.className = d.warning ? "w" : "e";
          li.innerHTML = '<button type="button"><span class="code">' + esc((d.warning ? "warning[" : "error[") + d.code + "]") +
            "</span>" + esc(d.message) + (d.line ? ' <span class="at">line ' + d.line + "</span>" : "") +
            (d.hint ? '<span class="hint">' + esc(d.hint) + "</span>" : "") + "</button>";
          li.querySelector("button").addEventListener("click", function () { goto(d.line); });
          if (d.fix) {
            var fx = document.createElement("button");
            fx.type = "button";
            fx.className = "fix";
            fx.textContent = "Fix: " + d.fix.label;
            fx.addEventListener("click", function () { applyFix(d.fix); });
            li.appendChild(fx);
          }
          ul.appendChild(li);
        });
        list.appendChild(ul);
      }
      var sigs = a.signatures || [], defs = a.types || [];
      var html = "";
      if (sigs.length) html += "<h3>Functions</h3><div class=\"sigs\">" + sigs.map(function (s) { return "<div>" + esc(s) + "</div>"; }).join("") + "</div>";
      if (defs.length) {
        html += '<h3>Definitions</h3><div class="table-wrap"><table class="sigs"><thead><tr><th>World</th><th>Name</th><th>Type</th></tr></thead><tbody>' +
          defs.map(function (t) { return "<tr><td>" + esc(t.world || "(top level)") + "</td><td>" + esc(t.name) + "</td><td>" + esc(t.type) + "</td></tr>"; }).join("") +
          "</tbody></table></div>";
      }
      types.innerHTML = html || '<p class="empty">No functions or definitions yet.</p>';
      if (html) types.insertAdjacentHTML("beforeend", '<p class="empty">Inferred without running. <code>T</code> stands for any type, <code>\'a</code> for any unit, <code>any</code> for a value that can hold different types.</p>');
      paint();
      if (state.dataset.ready !== "1") ready();
    });
  }

  // Edits count bytes of UTF-8; the editor counts UTF-16 units.
  function unitIndex(text, bytes) {
    var b = 0, i = 0;
    while (i < text.length && b < bytes) {
      var c = text.codePointAt(i);
      b += c < 0x80 ? 1 : c < 0x800 ? 2 : c < 0x10000 ? 3 : 4;
      i += c >= 0x10000 ? 2 : 1;
    }
    return i;
  }

  function applyFix(fix) {
    var text = src.value;
    fix.edits.slice().sort(function (a, b) { return b.start - a.start; }).forEach(function (e) {
      text = text.slice(0, unitIndex(text, e.start)) + e.text + text.slice(unitIndex(text, e.end));
    });
    src.value = text;
    src.dispatchEvent(new Event("input"));
    src.focus();
  }

  function goto(line) {
    if (!line) return;
    var lines = src.value.split("\n"), start = 0;
    for (var i = 0; i < line - 1 && i < lines.length; i++) start += lines[i].length + 1;
    src.focus();
    src.setSelectionRange(start, start + (lines[line - 1] || "").length);
    var lh = parseFloat(getComputedStyle(src).lineHeight) || 20;
    src.scrollTop = Math.max(0, (line - 4) * lh);
  }

  function run() {
    var text = src.value;
    state.textContent = "Running…";
    show("t-out");
    return E.call(E.RUN, text, seed()).then(function (a) {
      var out = $("v-out"), ev = $("v-evidence");
      var why = failed(a);
      if (why) { out.innerHTML = '<span class="err">' + esc(why) + "</span>"; state.textContent = "Stopped"; return; }
      var html = (a.stdout || "").split("\n").map(function (l) {
        return /^(Change|Changed input)/.test(l) ? '<span class="chg">' + esc(l) + "</span>" : esc(l);
      }).join("\n");
      if (a.error) html += '<span class="err">' + esc(a.error.rendered) + "</span>";
      out.innerHTML = html || '<span class="empty">The program printed nothing.</span>';
      ev.textContent = JSON.stringify(a.evidence, null, 2);
      state.textContent = (a.error ? "Stopped with error[" + a.error.code + "]" : "Ran") + " in " + Math.max(1, Math.round(a.ms)) + " ms";
      $("v-doc").dataset.for = "";
    });
  }

  function documentIt() {
    var view = $("v-doc");
    if (view.dataset.for === src.value) return;
    var text = src.value;
    E.call(E.DOC, text, 0).then(function (a) {
      view.dataset.for = text;
      var why = failed(a);
      view.innerHTML = why ? '<span class="err">' + esc(why) + "</span>" :
        a.error ? '<span class="err">' + esc(a.error.rendered) + "</span>" :
        esc(a.text) + '\n<span class="empty">This is the Markdown that mundivar doc writes.</span>';
    });
  }

  $("run").addEventListener("click", run);
  $("format").addEventListener("click", function () {
    E.call(E.FORMAT, src.value, 0).then(function (a) {
      if (a.text != null) { if (a.text !== src.value) setSource(a.text); state.textContent = "Formatted"; }
      else state.textContent = "Cannot format: " + (a.error && a.error.message ? a.error.message : failed(a));
    });
  });
  $("share").addEventListener("click", function () {
    var url = location.href.split("#")[0] + "#code=" + window.mundivarLink.encode(src.value);
    history.replaceState(null, "", url);
    var done = function () { state.textContent = "Link copied. It holds the whole program, so nothing is stored anywhere."; };
    if (navigator.clipboard) navigator.clipboard.writeText(url).then(done, function () { state.textContent = "Link is in the address bar"; });
    else state.textContent = "Link is in the address bar";
  });

  // ---- examples and start-up --------------------------------------------
  var pick = $("example");
  examples.forEach(function (ex, i) {
    var o = document.createElement("option");
    o.value = String(i);
    o.textContent = ex[0].replace(/_/g, " ");
    pick.appendChild(o);
  });
  var mine = document.createElement("option");
  mine.value = "";
  mine.textContent = "your program";
  pick.appendChild(mine);
  pick.addEventListener("change", function () {
    if (pick.value !== "") { setSource(examples[+pick.value][1]); run(); }
  });

  function ready() {
    state.dataset.ready = "1";
    state.textContent = "Ready. Ctrl Enter runs the program.";
  }

  var start = "";
  var m = location.hash.match(/code=([^&]+)/);
  if (m) { try { start = window.mundivarLink.decode(m[1]); pick.value = ""; } catch (err) { start = ""; } }
  if (!start) { try { start = localStorage.getItem(DRAFT) || ""; if (start) pick.value = ""; } catch (err) { start = ""; } }
  if (!start && examples.length) { start = examples[0][1]; pick.value = "0"; }
  src.value = start;
  paint();
  E.load().then(function () { check(); run(); }, function (err) {
    state.textContent = "The interpreter could not start: " + err.message;
  });
})();

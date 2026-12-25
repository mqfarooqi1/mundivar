// The site's behaviour. Every page reads correctly without it: samples are
// plain text, the menu is a list of links. With it:
//  - Mundivar code samples are coloured (keywords, units after numbers,
//    strings, comments); output blocks stay as printed;
//  - the menu button opens the page list on narrow screens;
//  - Ctrl+K, or "/", or the search button, finds any page or section of the
//    site, from the index in generated.js;
//  - the chapter list marks the chapter being read.
(function () {
  "use strict";
  var KEYWORDS = "fn return if elif else while for in world metric compare explain track assume verify require and or not true false none break continue from where select order by limit group with at do show bundle sensitivity unit publish as across to then allow asof seed desc asc uses";
  var kw = {};
  KEYWORDS.split(" ").forEach(function (w) { kw[w] = true; });
  var esc = function (s) {
    return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  };
  var token = /(#[^\n]*)|("(?:[^"\\\n]|\\.)*")|(\d[\d_]*(?:\.\d+)?(?:e-?\d+)?%?)([ \t]*)(\[[^\]\n]+\]|[A-Za-z_][A-Za-z0-9_]*(?:\^\d+)?)?|([A-Za-z_][A-Za-z0-9_]*)/g;

  // Mundivar source as coloured HTML.
  function highlight(text) {
    var out = "";
    var last = 0;
    text.replace(token, function (m, com, str, num, gap, unit, word, at) {
      out += esc(text.slice(last, at));
      last = at + m.length;
      if (com) out += '<span class="c">' + esc(com) + "</span>";
      else if (str) out += '<span class="s">' + esc(str) + "</span>";
      else if (num) {
        out += esc(num) + esc(gap || "");
        if (unit) out += kw[unit] ? '<span class="k">' + esc(unit) + "</span>" : '<span class="u">' + esc(unit) + "</span>";
      } else if (word) out += kw[word] ? '<span class="k">' + word + "</span>" : esc(word);
      return m;
    });
    return out + esc(text.slice(last));
  }
  window.mundivarHighlight = highlight;

  document.querySelectorAll("pre.mdv").forEach(function (pre) {
    var text = pre.textContent;
    pre.innerHTML = highlight(text);
    // runnable samples open in the playground
    if (pre.hasAttribute("data-run") && document.body.dataset.page !== "playground") {
      var out = pre.nextElementSibling;
      var a = document.createElement("a");
      a.className = "try";
      a.href = "playground.html#code=" + encodeSource(text);
      a.textContent = "Open in the playground";
      (out && out.matches("pre.out") ? out : pre).insertAdjacentElement("afterend", a);
    }
  });

  // Source in a link: UTF-8, then base64 without padding, URL-safe.
  function encodeSource(text) {
    var bytes = new TextEncoder().encode(text);
    var bin = "";
    for (var i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
    return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  }
  function decodeSource(s) {
    var bin = atob(s.replace(/-/g, "+").replace(/_/g, "/"));
    var bytes = new Uint8Array(bin.length);
    for (var i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
    return new TextDecoder().decode(bytes);
  }
  window.mundivarLink = { encode: encodeSource, decode: decodeSource };

  // Narrow screens: the menu button shows and hides the page list.
  var menu = document.querySelector(".menu");
  var nav = document.getElementById("site-nav");
  if (menu && nav) {
    menu.addEventListener("click", function () {
      var open = nav.classList.toggle("open");
      menu.setAttribute("aria-expanded", open ? "true" : "false");
    });
  }

  // Search over the index of pages and sections.
  var index = window.MUNDIVAR_INDEX || [];
  var dialog, input, list, hits = [], at = 0;
  function build() {
    dialog = document.createElement("dialog");
    dialog.className = "finder";
    dialog.setAttribute("aria-label", "Search the site");
    dialog.innerHTML = '<input type="search" placeholder="Search pages and sections" aria-label="Search" autocomplete="off">' +
      '<ol role="listbox"></ol>';
    document.body.appendChild(dialog);
    input = dialog.querySelector("input");
    list = dialog.querySelector("ol");
    input.addEventListener("input", function () { at = 0; render(); });
    input.addEventListener("keydown", function (e) {
      if (e.key === "ArrowDown") { at = Math.min(at + 1, hits.length - 1); render(); e.preventDefault(); }
      else if (e.key === "ArrowUp") { at = Math.max(at - 1, 0); render(); e.preventDefault(); }
      else if (e.key === "Enter" && hits[at]) { location.href = hits[at][0]; dialog.close(); }
    });
    dialog.addEventListener("click", function (e) { if (e.target === dialog) dialog.close(); });
  }
  function score(entry, words) {
    var hay = (entry[1] + " " + entry[2] + " " + (entry[3] || "")).toLowerCase();
    var s = 0;
    for (var i = 0; i < words.length; i++) {
      var p = hay.indexOf(words[i]);
      if (p < 0) return -1;
      s += entry[1].toLowerCase().indexOf(words[i]) >= 0 ? 3 : 1;
    }
    return s;
  }
  function render() {
    var q = input.value.trim().toLowerCase();
    var words = q ? q.split(/\s+/) : [];
    hits = index
      .map(function (e, i) { return [e, words.length ? score(e, words) : (e[0].indexOf("#") < 0 ? 1 : -1), i]; })
      .filter(function (x) { return x[1] >= 0; })
      .sort(function (a, b) { return b[1] - a[1] || a[2] - b[2]; })
      .slice(0, 30)
      .map(function (x) { return x[0]; });
    list.innerHTML = "";
    if (!hits.length) {
      list.innerHTML = '<li class="none">Nothing matches. Try a keyword such as world, unit or evidence.</li>';
      return;
    }
    hits.forEach(function (h, i) {
      var li = document.createElement("li");
      var a = document.createElement("a");
      a.href = h[0];
      a.setAttribute("role", "option");
      a.setAttribute("aria-selected", i === at ? "true" : "false");
      a.innerHTML = "<span>" + esc(h[1]) + '</span><span class="where">' + esc(h[2]) + "</span>";
      li.appendChild(a);
      list.appendChild(li);
      if (i === at) a.scrollIntoView({ block: "nearest" });
    });
  }
  function openFinder() {
    if (!dialog) build();
    input.value = "";
    at = 0;
    render();
    dialog.showModal();
    input.focus();
  }
  document.querySelectorAll("[data-find]").forEach(function (b) { b.addEventListener("click", openFinder); });
  document.addEventListener("keydown", function (e) {
    var typing = /^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement.tagName);
    if ((e.key === "k" && (e.ctrlKey || e.metaKey)) || (e.key === "/" && !typing)) {
      e.preventDefault();
      openFinder();
    }
  });

  // The chapter list marks the chapter on screen.
  var tocLinks = document.querySelectorAll(".toc a[href^='#']");
  if (tocLinks.length && "IntersectionObserver" in window) {
    var byId = {};
    tocLinks.forEach(function (a) { byId[a.getAttribute("href").slice(1)] = a; });
    var seen = new IntersectionObserver(function (entries) {
      entries.forEach(function (en) {
        if (en.isIntersecting && byId[en.target.id]) {
          tocLinks.forEach(function (a) { a.classList.remove("here"); });
          byId[en.target.id].classList.add("here");
        }
      });
    }, { rootMargin: "-20% 0px -70% 0px" });
    Object.keys(byId).forEach(function (id) {
      var el = document.getElementById(id);
      if (el) seen.observe(el);
    });
  }
})();

// Colours Weltra code samples: keywords, units after numbers, strings,
// comments. Output blocks are left as printed. Without this script the
// samples still read correctly as plain text.
(function () {
  var KEYWORDS = "fn return if elif else while for in world metric compare explain track assume verify require and or not true false none break continue from where select order by limit group with at do show bundle sensitivity unit publish as across to then allow asof seed desc asc";
  var kw = {};
  KEYWORDS.split(" ").forEach(function (w) { kw[w] = true; });
  var esc = function (s) {
    return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  };
  var token = /(#[^\n]*)|("(?:[^"\\\n]|\\.)*")|(\d[\d_]*(?:\.\d+)?(?:e-?\d+)?%?)([ \t]*)(\[[^\]\n]+\]|[A-Za-z_][A-Za-z0-9_]*(?:\^\d+)?)?|([A-Za-z_][A-Za-z0-9_]*)/g;
  document.querySelectorAll("pre.wlt").forEach(function (pre) {
    var text = pre.textContent;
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
    out += esc(text.slice(last));
    pre.innerHTML = out;
  });
})();

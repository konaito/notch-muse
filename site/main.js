// NotchMuse landing page: language switch and the page's own notch.
(() => {
  "use strict";
  document.documentElement.classList.add("js");

  // ---------- Language ----------
  // Order: ?lang= in the URL, the choice saved by the switch, then the browser.
  // Japanese only when the browser's first language is Japanese; English otherwise.
  const STORAGE_KEY = "notchmuse-lang";
  const META = {
    en: {
      title: "NotchMuse — Muse, closer to you than Siri (unofficial, open source)",
      description:
        "Muse, closer to you than Siri. NotchMuse is an unofficial, open-source app that lets Muse, the AI agent, live in your Mac’s notch. Not affiliated with Meta. Only the source is published; you build it on your own Mac.",
    },
    ja: {
      title: "NotchMuse｜Muse を、Siri よりもあなたのそばに（非公式・オープンソース）",
      description:
        "Muse を、Siri よりもあなたのそばに。NotchMuse は、Mac のノッチに AI エージェントの Muse を住ませる、非公式・オープンソースのアプリです。Meta とは無関係です。ソースを公開していて、各自の Mac でビルドして使います。",
    },
  };

  const isLang = (v) => v === "en" || v === "ja";

  function storedLang() {
    try {
      return localStorage.getItem(STORAGE_KEY);
    } catch {
      return null;
    }
  }

  function initialLang() {
    const fromUrl = new URLSearchParams(location.search).get("lang");
    if (isLang(fromUrl)) return fromUrl;
    const saved = storedLang();
    if (isLang(saved)) return saved;
    const first = (navigator.languages && navigator.languages[0]) || navigator.language || "";
    return first.toLowerCase().startsWith("ja") ? "ja" : "en";
  }

  let lang = "en";

  function applyLang(next) {
    lang = next;
    document.documentElement.lang = next;
    document.title = META[next].title;
    const description = document.querySelector('meta[name="description"]');
    if (description) description.setAttribute("content", META[next].description);
    for (const button of document.querySelectorAll(".lang-option")) {
      button.setAttribute("aria-pressed", String(button.dataset.lang === next));
    }
    renderStatus();
  }

  for (const button of document.querySelectorAll(".lang-option")) {
    button.addEventListener("click", () => {
      const next = button.dataset.lang;
      if (!isLang(next)) return;
      try {
        localStorage.setItem(STORAGE_KEY, next);
      } catch {
        // Private mode: the switch still works for this visit.
      }
      const url = new URL(location.href);
      if (url.searchParams.has("lang")) {
        url.searchParams.set("lang", next);
        history.replaceState(null, "", url);
      }
      applyLang(next);
    });
  }

  // ---------- Notch ----------
  // Labels match the app's own status strings (src/i18n.ts).
  const TEXT = {
    en: {
      idle: "Idle",
      thinking: "Thinking",
      unread: "New",
      approval: "2 to approve",
      peekIdle: "Muse lives on this Mac",
      peekCaption: "Focus time",
    },
    ja: {
      idle: "待機中",
      thinking: "考え中",
      unread: "新着",
      approval: "承認待ち 2件",
      peekIdle: "Muse はこの Mac に住んでいます",
      peekCaption: "集中タイム",
    },
  };

  const notch = document.getElementById("notch");
  const statusText = document.getElementById("notch-status-text");
  const peekText = document.getElementById("notch-peek");
  const canHover = window.matchMedia("(hover: hover)").matches;
  // With reduced motion, demos show one still state instead of looping.
  const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  // If the avatar cannot load, drop the image so the plain dot shows. The error may fire before this deferred script runs.
  const avatar = notch.querySelector(".notch-avatar img");
  if (avatar) {
    const dropAvatar = () => {
      avatar.hidden = true;
    };
    if (avatar.complete && avatar.naturalWidth === 0) dropAvatar();
    else avatar.addEventListener("error", dropAvatar);
  }

  let status = "idle";
  let peekKey = "";
  let userOpen = false; // opened by the visitor (hover, click, keys)
  let pinned = false; // opened by click or keys; hover-out does not close it
  let leaveTimer = 0;
  let demoTimers = [];

  function renderStatus() {
    if (!notch) return;
    notch.dataset.status = status;
    statusText.textContent = TEXT[lang][status];
    peekText.textContent = peekKey ? TEXT[lang][peekKey] : "";
  }

  function setState(state) {
    notch.dataset.state = state;
    notch.setAttribute("aria-expanded", String(state === "open"));
  }

  function openByUser(pin) {
    clearTimeout(leaveTimer);
    userOpen = true;
    pinned = pinned || pin;
    setState("open");
  }

  function closeByUser() {
    userOpen = false;
    pinned = false;
    // Closing by hand wins over the "open" demo; it reopens only on the next scroll into it.
    if (activeDemo === "open") {
      clearDemo();
      setState("closed");
    } else {
      runDemo(activeDemo);
    }
  }

  // ---------- Scroll-driven demos ----------
  let activeDemo = "";

  function clearDemo() {
    for (const t of demoTimers) clearTimeout(t);
    demoTimers = [];
  }

  function later(ms, fn) {
    demoTimers.push(setTimeout(fn, ms));
  }

  function runDemo(name) {
    clearDemo();
    if (userOpen) return;
    peekKey = "";
    status = "idle";
    switch (name) {
      case "open":
        setState("open");
        break;
      case "unread":
        setState("closed");
        status = "unread";
        break;
      case "caption": {
        if (reduceMotion) {
          peekKey = "peekCaption";
          setState("peek");
          break;
        }
        const loop = () => {
          peekKey = "peekCaption";
          setState("peek");
          renderStatus();
          later(3200, () => {
            setState("closed");
            later(1600, loop);
          });
        };
        setState("closed");
        later(300, loop);
        break;
      }
      case "thinking": {
        if (reduceMotion) {
          setState("closed");
          status = "approval";
          break;
        }
        const steps = ["thinking", "approval", "idle"];
        let i = 0;
        const loop = () => {
          status = steps[i % steps.length];
          i += 1;
          renderStatus();
          later(1800, loop);
        };
        setState("closed");
        loop();
        break;
      }
      default:
        setState("closed");
    }
    renderStatus();
  }

  function setupNotch() {
    if (!notch) return;

    if (canHover) {
      notch.addEventListener("pointerenter", (e) => {
        if (e.pointerType === "mouse") openByUser(false);
      });
      notch.addEventListener("pointerleave", (e) => {
        if (e.pointerType !== "mouse" || pinned) return;
        leaveTimer = setTimeout(closeByUser, 250);
      });
    }

    notch.addEventListener("click", () => {
      if (pinned) closeByUser();
      else openByUser(true);
    });

    document.addEventListener("keydown", (e) => {
      if (e.ctrlKey && e.altKey && e.code === "KeyM") {
        e.preventDefault();
        if (userOpen) closeByUser();
        else openByUser(true);
      } else if (e.key === "Escape" && userOpen) {
        closeByUser();
      }
    });

    document.addEventListener("pointerdown", (e) => {
      if (pinned && !notch.contains(e.target)) closeByUser();
    });

    // A feature section drives the notch while it crosses the middle of the screen.
    const features = [...document.querySelectorAll(".feature[data-demo]")];
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          entry.target.classList.toggle("is-active", entry.isIntersecting);
        }
        const current = features.find((f) => f.classList.contains("is-active"));
        const next = current ? current.dataset.demo : "";
        if (next !== activeDemo) {
          activeDemo = next;
          runDemo(activeDemo);
        }
      },
      { rootMargin: "-45% 0px -45% 0px" },
    );
    for (const f of features) observer.observe(f);

    // On arrival, peek once the way the app does when it starts.
    if (reduceMotion) return;
    later(900, () => {
      if (userOpen || activeDemo) return;
      peekKey = "peekIdle";
      setState("peek");
      renderStatus();
      later(3200, () => {
        if (userOpen || activeDemo) return;
        peekKey = "";
        setState("closed");
        renderStatus();
      });
    });
  }

  applyLang(initialLang());
  setupNotch();
})();

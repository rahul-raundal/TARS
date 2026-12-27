// The page of the drawing window. Tars gives it a drawing and takes back a
// picture that has the drawing inside, so both are one file.
import {
  Excalidraw,
  MainMenu,
  THEME,
  exportToBlob,
  getNonDeletedElements,
  hashElementsVersion,
  loadFromBlob,
} from "@excalidraw/excalidraw";
import { createElement as h, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";

/** How long the user has to pause before the picture is made again. */
const PAUSE = 700;
/** Pixels of the picture for each one of the drawing. `tars_core` knows it. */
const SCALE = 2;
/** Larger pictures fail in some programs, and take long to make. */
const LARGEST = 8000;
const PADDING = 16;

const start = window.tarsStart;
let api = null;
let sent = null;
let timer = null;
/** The saves so far, one after another. */
let queue = Promise.resolve();

/** Changes when the drawing does, and not when it is only looked at. */
function version() {
  const files = Object.keys(api.getFiles()).length;
  const paper = api.getAppState().viewBackgroundColor;
  return `${hashElementsVersion(api.getSceneElements())}/${files}/${paper}`;
}

async function send() {
  clearTimeout(timer);
  const now = version();
  if (now === sent) return;
  const elements = getNonDeletedElements(api.getSceneElements());
  if (elements.length === 0) {
    await post("/empty", null);
  } else {
    const picture = await exportToBlob({
      elements,
      files: api.getFiles(),
      appState: {
        ...api.getAppState(),
        exportBackground: true,
        exportEmbedScene: true,
        exportWithDarkMode: false,
      },
      exportPadding: PADDING,
      mimeType: "image/png",
      getDimensions: (width, height) => {
        const scale = Math.min(SCALE, LARGEST / Math.max(width, height));
        return { width: width * scale, height: height * scale, scale };
      },
    });
    await post("/picture", picture);
  }
  sent = now;
}

async function post(path, body) {
  const answer = await fetch(path, { method: "POST", body });
  if (!answer.ok) throw new Error(`Tars answered ${answer.status}`);
}

function save() {
  queue = queue.then(send).catch((error) => {
    console.error(error);
    api?.setToast({
      message: "This drawing could not be saved. Try again with Ctrl+S.",
      closable: true,
      duration: Infinity,
    });
    throw error;
  });
  // Later saves still run.
  const result = queue;
  queue = queue.catch(() => {});
  return result;
}

function changed() {
  if (!api || sent === null || version() === sent) return;
  clearTimeout(timer);
  timer = setTimeout(() => save().catch(() => {}), PAUSE);
}

/** Tars calls this when it could not store what it got. */
window.tarsAgain = () => {
  if (sent !== null) sent = "";
};

/** Tars calls this before it closes the window. */
window.tarsFinish = async () => {
  // Words that are still being typed belong to the drawing too.
  if (document.activeElement instanceof HTMLTextAreaElement) {
    document.activeElement.blur();
    await new Promise((done) => setTimeout(done, 50));
  }
  const saved = api && sent !== null ? save() : Promise.resolve();
  saved.then(
    () => post("/finished", null),
    () => post("/failed", null),
  );
};

async function load() {
  const answer = await fetch("/drawing");
  if (answer.status === 204) return null;
  if (!answer.ok) throw new Error(`Tars answered ${answer.status}`);
  const { elements, appState, files } = await loadFromBlob(
    await answer.blob(),
    null,
    null,
  );
  return { elements, appState, files, scrollToContent: true };
}

function App({ drawing }) {
  const [isDark, setDark] = useState(start.dark);
  useEffect(() => {
    window.tarsDark = setDark;
  }, []);
  return h(
    Excalidraw,
    {
      excalidrawAPI: (given) => {
        api = given;
      },
      initialData: drawing,
      onChange: () => {
        if (sent === null && api) {
          // The first change is the drawing being opened.
          sent = version();
          post("/ready", null).catch(console.error);
        } else {
          changed();
        }
      },
      theme: isDark ? THEME.DARK : THEME.LIGHT,
      name: "Drawing",
      autoFocus: true,
      handleKeyboardGlobally: true,
      aiEnabled: false,
      // Web pages in a drawing would contact other computers.
      validateEmbeddable: false,
      UIOptions: {
        canvasActions: {
          export: false,
          loadScene: false,
          saveAsImage: false,
          saveToActiveFile: false,
          toggleTheme: false,
        },
      },
    },
    h(
      MainMenu,
      null,
      h(MainMenu.DefaultItems.SearchMenu),
      h(MainMenu.DefaultItems.Help),
      h(MainMenu.DefaultItems.ClearCanvas),
      h(MainMenu.Separator),
      h(MainMenu.DefaultItems.ChangeCanvasBackground),
    ),
  );
}

window.addEventListener(
  "keydown",
  (event) => {
    if (!event.ctrlKey || event.altKey || event.shiftKey) return;
    const key = event.key.toLowerCase();
    if (key !== "s" && key !== "w") return;
    event.preventDefault();
    event.stopPropagation();
    if (key === "s") save().then(() => post("/save", null)).catch(console.error);
    else post("/close", null).catch(console.error);
  },
  true,
);

load().then(
  (drawing) => createRoot(document.getElementById("draw")).render(h(App, { drawing })),
  (error) => {
    // Nothing is shown to draw on, so that the old drawing can't be replaced.
    console.error(error);
    document.getElementById("draw").textContent = "This drawing can't be read.";
    post("/unreadable", null).catch(console.error);
  },
);

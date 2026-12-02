import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./styles/index.css";
import "./styles/phone/index.css";
import { restoreTheme } from "./platform/startTheme";
import { command } from "./platform/native";

function render() {
  createRoot(document.getElementById("root")!).render(<App />);
}

async function start() {
  await command("resume_storage").catch(() => {});

  if (import.meta.env.VITE_KLADDE_NATIVE_QA !== "1") {
    render();

    return;
  }

  const { run } = await import("../qa/scenario");

  await run(render);
}

restoreTheme();
void start();

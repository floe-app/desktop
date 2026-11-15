import { useState } from "react";
import "./App.css";
import { Button } from "./button";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";

function App() {
  const [clicked, setClicked] = useState(false);
  const [name, setName] = useState("");

  async function greet() {
    const msg = await invoke<string>("greet", { name: "Letov" });
    setName(msg);
  }

  return (
    <main className="flex flex-col gap-3 p-5">
      <div className="flex flex-row items-center gap-3">
        <p aria-live="polite" className="text-sm text-neutral-300">
          {clicked ? "clicked" : "not clicked"}
        </p>
        <Button onClick={() => setClicked(true)}>Click</Button>
        <Button variant="secondary" onClick={() => setClicked(false)}>Reset</Button>
        <Button>Record</Button>
        <Button onClick={greet}>Greet</Button>
        <Button onClick={() => void getCurrentWindow().setTheme("dark")}>Dark</Button>
        <Button onClick={() => void getCurrentWindow().setTheme("light")}>Light</Button>
      </div>
      <p>greet: {name || "no name"}</p>
    </main>
  );
}

export default App;

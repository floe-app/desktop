import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Button } from "./button";

function App() {
  const [isRecording, setIsRecording] = useState(false);
  const [videoPath, setVideoPath] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function recordScreen() {
    setIsRecording(true);
    setVideoPath(null);
    setError(null);

    try {
      const path = await invoke<string>("record_screen");
      setVideoPath(path);
    } catch (err) {
      setError(String(err));
    } finally {
      setIsRecording(false);
    }
  }

  return (
    <main className="min-h-screen bg-zinc-950 px-6 py-12 text-zinc-100">
      <section className="mx-auto flex max-w-lg flex-col gap-6 rounded-xl border border-zinc-800 bg-zinc-900 p-6">
        <header>
          <h1 className="text-xl font-semibold">Screen recording</h1>
          <p className="mt-1 text-sm text-zinc-400">
            Record a 5-second clip and save it temporarily.
          </p>
        </header>

        <Button
          type="button"
          onClick={recordScreen}
          disabled={isRecording}
          className="w-full"
        >
          {isRecording ? "Recording…" : "Record"}
        </Button>

        <p role="status" aria-live="polite" className="text-sm text-zinc-400">
          {isRecording ? "Recording your screen…" : "Ready"}
        </p>

        {error && (
          <p role="alert" className="wrap-break-word text-sm text-red-400">
            {error}
          </p>
        )}

        {videoPath && (
          <div className="space-y-2">
            <p className="text-sm font-medium text-zinc-300">Saved video</p>
            <code className="block break-all rounded-md bg-zinc-950 p-3 text-xs text-zinc-300">
              {videoPath}
            </code>
          </div>
        )}
      </section>
    </main>
  );
}

export default App;

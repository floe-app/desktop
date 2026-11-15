import { useState } from "react";
import "./App.css";
import { Button } from "./button";

function App() {
    let [clicked, setClicked] = useState(false);

    function click() {
        setClicked(true)
    }

    function reset() {
        setClicked(false)
    }

    return (
        <main className="container">
            <div className="p-5">
                <p>{clicked ? "" : "not"} clicked</p>
                <div className="flex items-center gap-2">
                  <Button onClick={click}>Click</Button>
                  <Button onClick={reset}>Reset</Button>
                </div>
            </div>
      </main>
    );
}

export default App;

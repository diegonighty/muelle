import { mount } from "svelte";
import "@xterm/xterm/css/xterm.css";
import "./themes.css";
import "./app.css";
import App from "./App.svelte";

const target = document.getElementById("app");
if (!target) throw new Error("missing #app");

export default mount(App, { target });

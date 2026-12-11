import { render } from "solid-js/web";
import "../styles/tokens.css";
import "../styles/overlay.css";
import { OverlayApp } from "./OverlayApp";

const root = document.getElementById("root");
if (root) {
  render(() => <OverlayApp />, root);
}

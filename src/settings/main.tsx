import { render } from "solid-js/web";
import "../styles/tokens.css";
import "../styles/settings.css";
import { SettingsApp } from "./SettingsApp";

const root = document.getElementById("root");
if (root) {
  render(() => <SettingsApp />, root);
}

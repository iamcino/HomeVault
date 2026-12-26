// Answers the pages, as the background of the extension does there.

import { calls, safely } from "./calls.js";

const BROWSERS = [["Edg", "Edge"], ["OPR", "Opera"], ["SamsungBrowser", "Samsung Internet"], ["Firefox", "Firefox"], ["FxiOS", "Firefox"], ["CriOS", "Chrome"], ["Chrome", "Chrome"], ["Safari", "Safari"]];
const SYSTEMS = [["Android", "Android"], ["iPhone", "iPhone"], ["iPad", "iPad"], ["Windows", "Windows"], ["Mac OS", "macOS"], ["CrOS", "ChromeOS"], ["Linux", "Linux"]];

async function deviceName() {
  const nameIn = (all) => all.find(([sign]) => navigator.userAgent.includes(sign))?.[1];
  return ["Web", nameIn(BROWSERS), nameIn(SYSTEMS)].filter(Boolean).join(", ");
}

const all = calls(deviceName);
export const answer = ({ type, ...rest }) => safely((async () => all[type](rest))());

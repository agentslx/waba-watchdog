// Phosphor icons (regular weight) inlined as SVG at build time: no icon font, no JS.
import arrowRight from "@phosphor-icons/core/assets/regular/arrow-right.svg?raw";
import caretDown from "@phosphor-icons/core/assets/regular/caret-down.svg?raw";
import chartLineUp from "@phosphor-icons/core/assets/regular/chart-line-up.svg?raw";
import check from "@phosphor-icons/core/assets/regular/check.svg?raw";
import checkCircle from "@phosphor-icons/core/assets/regular/check-circle.svg?raw";
import clock from "@phosphor-icons/core/assets/regular/clock.svg?raw";
import envelopeSimple from "@phosphor-icons/core/assets/regular/envelope-simple.svg?raw";
import gauge from "@phosphor-icons/core/assets/regular/gauge.svg?raw";
import globeSimple from "@phosphor-icons/core/assets/regular/globe-simple.svg?raw";
import info from "@phosphor-icons/core/assets/regular/info.svg?raw";
import lifebuoy from "@phosphor-icons/core/assets/regular/lifebuoy.svg?raw";
import lockKey from "@phosphor-icons/core/assets/regular/lock-key.svg?raw";
import receipt from "@phosphor-icons/core/assets/regular/receipt.svg?raw";
import rocketLaunch from "@phosphor-icons/core/assets/regular/rocket-launch.svg?raw";
import shieldCheck from "@phosphor-icons/core/assets/regular/shield-check.svg?raw";
import squaresFour from "@phosphor-icons/core/assets/regular/squares-four.svg?raw";
import translate from "@phosphor-icons/core/assets/regular/translate.svg?raw";
import userPlus from "@phosphor-icons/core/assets/regular/user-plus.svg?raw";
import usersThree from "@phosphor-icons/core/assets/regular/users-three.svg?raw";
import wrench from "@phosphor-icons/core/assets/regular/wrench.svg?raw";

export const ICONS = {
  arrowRight,
  caretDown,
  chartLineUp,
  check,
  checkCircle,
  clock,
  envelopeSimple,
  gauge,
  globeSimple,
  info,
  lifebuoy,
  lockKey,
  receipt,
  rocketLaunch,
  shieldCheck,
  squaresFour,
  translate,
  userPlus,
  usersThree,
  wrench,
} as const;

export type IconName = keyof typeof ICONS;

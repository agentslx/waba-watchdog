// Phosphor icons (regular weight) inlined as SVG at build time: no icon font, no JS.
import arrowRight from "@phosphor-icons/core/assets/regular/arrow-right.svg?raw";
import arrowsLeftRight from "@phosphor-icons/core/assets/regular/arrows-left-right.svg?raw";
import bellRinging from "@phosphor-icons/core/assets/regular/bell-ringing.svg?raw";
import binoculars from "@phosphor-icons/core/assets/regular/binoculars.svg?raw";
import caretDown from "@phosphor-icons/core/assets/regular/caret-down.svg?raw";
import chartLineUp from "@phosphor-icons/core/assets/regular/chart-line-up.svg?raw";
import check from "@phosphor-icons/core/assets/regular/check.svg?raw";
import envelopeSimple from "@phosphor-icons/core/assets/regular/envelope-simple.svg?raw";
import files from "@phosphor-icons/core/assets/regular/files.svg?raw";
import gauge from "@phosphor-icons/core/assets/regular/gauge.svg?raw";
import globeSimple from "@phosphor-icons/core/assets/regular/globe-simple.svg?raw";
import info from "@phosphor-icons/core/assets/regular/info.svg?raw";
import lifebuoy from "@phosphor-icons/core/assets/regular/lifebuoy.svg?raw";
import lockKey from "@phosphor-icons/core/assets/regular/lock-key.svg?raw";
import pencilSimpleLine from "@phosphor-icons/core/assets/regular/pencil-simple-line.svg?raw";
import plugsConnected from "@phosphor-icons/core/assets/regular/plugs-connected.svg?raw";
import prohibit from "@phosphor-icons/core/assets/regular/prohibit.svg?raw";
import receipt from "@phosphor-icons/core/assets/regular/receipt.svg?raw";
import shieldCheck from "@phosphor-icons/core/assets/regular/shield-check.svg?raw";
import slackLogo from "@phosphor-icons/core/assets/regular/slack-logo.svg?raw";
import trendDown from "@phosphor-icons/core/assets/regular/trend-down.svg?raw";
import webhooksLogo from "@phosphor-icons/core/assets/regular/webhooks-logo.svg?raw";

export const ICONS = {
  arrowRight,
  arrowsLeftRight,
  bellRinging,
  binoculars,
  caretDown,
  chartLineUp,
  check,
  envelopeSimple,
  files,
  gauge,
  globeSimple,
  info,
  lifebuoy,
  lockKey,
  pencilSimpleLine,
  plugsConnected,
  prohibit,
  receipt,
  shieldCheck,
  slackLogo,
  trendDown,
  webhooksLogo,
} as const;

export type IconName = keyof typeof ICONS;

# Decision 0070: Color vision modes live in kGraf's own theme code, chosen by measurement

**Status:** Accepted
**Related:** [decision 0066](0066-a-project-switcher-in-the-guide.md)

## In short

kGraf uses five colors that each carry a meaning: progress, danger, needs input, selection and neutral. It offers extra color sets for four kinds of color vision deficiency, chosen by computer simulation. Color is never the only cue.

## Context

With a color vision deficiency, one default palette does not keep the five meanings apart.

## Decision

- **Four modes besides standard:** protanopia, deuteranopia, tritanopia and achromatopsia (no color vision). Each has its own five colors for the dark page, light page and graph view. Set in Settings, Appearance. It applies at once, without restart.
- **Chosen by simulation.** The Machado, Oliveira and Fernandes (2009) model at full severity (achromatopsia is simulated as relative luminance), with distinctness measured by CIEDE2000.
- **Bars.** The three dichromacy modes keep a simulated difference of at least 20 between every pair on every surface (measured minimums 20.9 to 28.2). Achromatopsia has only brightness to work with and must also meet text contrast, so it cannot exceed about 10. Its bar is 9.5 (measured 9.75 to 10.7). Tests enforce these.
- **Contrast** meets WCAG AA: 4.5:1 for colored text and icons on a page, 3:1 for marks on the graph and for the progress color.
- **Second cue.** Every colored mark also has a word, icon or shape. In achromatopsia the five brightness levels are ordered consistently as well.

## Options rejected

- **Simulating the deficiency at paint time:** costs every frame and touches the whole renderer, for no better result.
- **One colorblind-safe palette for all conditions:** more constrained and worse for any one of them.

## Consequences and limits

The simulations are models. They are not a test with users who have these conditions.

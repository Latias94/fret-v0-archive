# `fret-ui-kit`

`fret-ui-kit` is a frozen pre-vNext policy aggregate. It remains for unmigrated consumers and is
scheduled for deletion.

Its current contents are being separated by ownership:

- universal element authoring mechanism moves to `fret-ui`;
- pure interaction state moves to `fret-ui-headless`;
- design-system-neutral composition moves to `fret-ui-primitives`;
- visual and product policy moves to recipe crates such as `fret-ui-shadcn`;
- domain-specific behavior stays with its domain owner.

Do not add broad preludes, conversion traits, installers, state models, or new consumers here.
Existing APIs and tests are migration evidence, not a vNext component-authoring surface. See ADR
0338 and U14/U16/U21/U23 in the active plan.

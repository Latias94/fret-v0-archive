# U27 historical allocation-stack intake

This is a read-only analysis of the already archived U26 frame-heap profile from
`ca8f077e12c8866917401cc8d0a2ed844d85c146`. It runs no new workload. Original profile/manifest
digests, all source anchors, expanded stacks and arithmetic are retained in `raw-analysis.zip`;
`manifest.json` hashes every archive member and the archive. The original intake is kept verbatim.

The one profile spans three row scales, several actions per scale, initial publications and
cleanup. Its 1,029 allocation program points sum to 6,373,441,845 cumulative requested bytes and
4,991,103 events, including realloc accounting. The top ten distinct program points account for
62.5692% of that byte total. These are disjoint allocation sites, not inclusive ancestor sums.
They are neither local-update costs, exclusive owner bytes, copied bytes nor a live-set peak.

The largest point is frame-record backing storage: 970,772,200 bytes, with inline descriptions
and directory roles that cannot be separated from this stack. Four top-ten layout/scene points
total 1,770,916,180 bytes. Explicitly identified kernel Boxes plus Node slots across eight points
total 489,672,768 bytes; ten preserved-shell child-buffer points total 125,072,640 bytes. This
limited comparison does not prove the total cost or removable portion of either U27 mechanism.
Another 1,003 points (2,152,793,657 bytes; 33.7776%) remain unclassified by this bounded intake.

The next measurement should isolate one warmed local-update allocation window at a fixed scale,
while retaining its actual construction/phase counters. It must not infer point contributions
by applying whole-profile percentages to a frame delta, or treat preexisting untracked storage
as released. Shared descriptions, mutable kernel custody, directory work and layout/scene costs
remain separate mechanisms; this analysis selects no production representation and closes none
of U26/U27/U29.

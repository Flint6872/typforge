= 23948

== a jejfij

#table(
  columns: (1fr, 1fr, 1fr),
  // Or simply: columns: 3
  inset: 8pt,
  align: horizon,

  // Row 1 (Header)
  table.header([*Column 1*], [*Column 2*], [*Column 3*]),

  // Row 2
  [Row 2, Col 1], [Row 2, Col 2], [Row 2, Col 3],

  // Row 3
  [Row 3, Col 1], [Row 3, Col 2], [Row 3, Col 3],

  // Row 4
  [Row 4, Col 1], [Row 4, Col 2], [Row 4, Col 3],
)

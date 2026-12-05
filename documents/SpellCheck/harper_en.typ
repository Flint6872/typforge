#set page(paper: "us-letter", margin: 1in)
#set text(size: 11pt)

#let project_name = "Typst Editor"
#let error_count = 14

= Grammar and Style Verification Suite

This document tests how well the `harper-core` engine integrates with #project_name. Ideally, the parser should flag prose mistakes while ignoring Typst code, inline math like $x^2 + y^2 = z^2$, and variable names such as `error_count`.

== Common Spelling and Typo Checks

Sometimes a writer types to fast and makes simple mistakes. For example, they might write *definately* instead of definitely, or *seperate* instead of separate. Repeated words are another common issue that the linter should catch right away.

== Grammar and Agreement Errors

- *Subject-Verb Agreement:* The list of configuration options are very long. Each of the developers have their own preferred workflow.
- *Article Usage:* She is an university student working on a open-source project. We found a unusual bug in the rendering pipeline.
- *Tense and Word Choice:* Yesterday, the compiler run successfully without any warnings. Their going to deploy the update over they're, using there new build script.

== Punctuation and Capitalization

the first word of a sentence should always be capitalized. Additionally , spacing around punctuation matters! You should never put a space before a comma,or forget a space after one. What about sentences that end with multiple question marks??

== Syntax Exclusion Zones (Should Not Flag)

The spellchecker must skip raw code blocks, labels, and citations so valid markup does not generate false positives:

```rust
fn main() {
    let mut cfg_val = "teh_intentional_typo_in_code";
    println!("Testing harper-core: {}", cfg_val);
}
```

You can  cite external literature like @einstein1905 without triggering spelling warnings on the keys.

#heading(outlined: false)[Notes] <sec:config>
If your span offsets remain accurate after bolding *seperate* words or inserting #emph[italicized] grammar mistakes like _it's own_, your source-to-rendered offset mapping is working properly.


//Engineering, IT	"ieee"
//Psychology, Life Sciences	"apa"
//Social sciences	"chicago-author-date"
//Humanities	"mla", "chicago-notes", "harvard-cite-them-right"
//Economics	"harvard-cite-them-right"
//Physics	"american-physics-society"

#bibliography("bibtxt.bib", style: "mla")

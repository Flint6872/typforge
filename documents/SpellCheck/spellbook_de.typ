#set page(paper: "a4", margin: 2.5cm)
#set text(lang: "de", size: 11pt)

#let projekt_name = "Typst-Textverarbeitung"

= Rechtschreibprüfung für die deutsche Sprache

Dieses Dokument prüft, wie zuverlässig die Bibliothek `spellbook` deutsche Wörter, Umlaute und zusammengesetzte Hauptwörter im #projekt_name erkennt.

== Korrekte Wörter und Komposita (Keine Fehler)

Ein guter Hunspell-Algorithmus muss lange Zusammensetzungen und typische Sonderzeichen problemlos akzeptieren:
- *Umlaute und Eszett:* Straße, Maßnahme, Fußgänger, Äpfel, Ölheizung, Überprüfung.
- *Zusammengesetzte Wörter:* Donaudampfschifffahrtsgesellschaft, Rechtsschutzversicherungsgesellschaften, Textverarbeitungsprogramm, Benutzeroberfläche.
- *Konjugierte Verben:* schreiben, schrieb, geschrieben, läuft, gelaufen.

== Absichtliche Rechtschreibfehler (Sollten markiert werden)

In diesem Abschnitt befinden sich typische Tippfehler und falsche Schreibweisen:
- *Fehlende oder falsche Umlaute:* Strasse (in Deutschland falsch, in der Schweiz erlaubt), Massnahme, Uberprufung, schreibn.
- *Buchstabendreher und Tippfehler:* Dokumentatoin, Rechtschriebung, Kompilierfehler, Programmiersparche, Wörtebuch.
- *Formatierte Fehler:* Ein Fehler im *fetten* Text wie *unabhängigkiet* oder im #emph[kursiven] Text wie _Entwicklunsgumgebung_ testet die genauen Zeichenpositionen.

== Ausschlussbereiche für Typst-Syntax (Ignorieren)

Mathematische Formeln wie $sum_(i=1)^n x_i = alpha + beta$, Zitate wie @einstein1905 und Quellcode dürfen keine Rechtschreibfehler auslösen:

```rust
fn pruefe_rechtschreibung() {
    let fehlerhafter_bezeichner = "Tippfehler_im_Code";
    println!("{}", fehlerhafter_bezeichner);
}
```

#bibliography("bibtxt.bib")

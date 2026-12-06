#set page(paper: "a4", margin: 2.5cm)
#set text(lang: "es", font: "New Computer Modern", size: 11pt)

#let nombre_proyecto = "Procesador Typst"

= Prueba de Ortografía en Español

Este documento verifica la integración del motor `spellbook` con #nombre_proyecto para validar palabras en español, signos diacríticos y exclusiones de sintaxis.

== Palabras Correctas y Morfología (Sin errores)

El diccionario Hunspell debe aceptar conjugaciones complejas, pronombres enclíticos y caracteres especiales:
- *Acentos y eñes:* Canción, árbol, teléfono, murciélago, lingüística, pingüino, año, España, diseño.
- *Pronombres enclíticos:* Escribirlo, dígamelo, corrigiéndolo, enviárselo.
- *Vocabulario técnico:* Compilador, tipografía, documento, biblioteca, interfaz, rendimiento.

== Errores Ortográficos Intencionales (Deben marcarse)

Esta sección contiene errores comunes de acentuación y escritura que el corrector debe detectar:
- *Falta de tilde (palabras inválidas sin acento):* Arbol, telefono, cancion, linguistica, tipografia,pagina.
- *Errores de consonantes (b/v, c/s/z, h):* Viblioteca, escribiendoce, haser, desarrolllo, ortografia.
- *Errores con formato:* Un error dentro de texto en *negrita* como *procesadór* o en #emph[cursiva] como _correción_ comprueba el mapeo de posiciones.

== Zonas de Exclusión de Sintaxis (No marcar)

Las expresiones matemáticas como $integral_0^infinity e^(-x) dif x = 1$, etiquetas como @sec:notas y bloques de código deben ser ignorados por el corrector:

```rust
fn verificar_ortografia() {
    let variable_con_error = "Palabra_inventada_en_codigo";
    println!("{}", variable_con_error);
}
```

== Sección de Notas <sec:notas>
Si los desplazamientos de caracteres siguen siendo exactos después de etiquetas y bloques de código, el analizador funciona correctamente.

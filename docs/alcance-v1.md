# Alcance de la v1

repo-brief escanea un repositorio y escribe su `AGENTS.md`. Con `--claude` también prepara `CLAUDE.md`. Nada más.

## Qué escanea

Solo lee archivos: no usa IA ni red, y no ejecuta nada del repositorio.

- **Comandos** para instalar, compilar, correr, probar, revisar y formatear, en Rust, Node.js, Python, Go, Java y Kotlin, más los de `Makefile` y `justfile`.
- **Monorepos**: busca proyectos hasta tres carpetas de profundidad y lista hasta 12.
- **Contexto**: lenguajes, versiones, carpetas principales, CI y documentos.

Un comando se incluye solo si hay evidencia de que el proyecto lo usa. Por ejemplo, clippy aparece si está en CI o tiene configuración. Los scripts de deploy o publicación no se listan, y tampoco los que quedan esperando, como `test:watch`.

## Qué escribe en AGENTS.md

Un bloque entre marcadores con esos datos y el recordatorio de correr los chequeos antes de terminar. No incluye un resumen de la arquitectura: en un [estudio de 2026](https://arxiv.org/html/2602.11988v1), los archivos generados con IA empeoraron un poco los resultados y subieron el costo más de 20%, y los resúmenes no ayudaron a los agentes a encontrar antes los archivos. Los autores recomiendan dejar solo lo mínimo.

| Situación | Qué hace |
| --- | --- |
| No existe `AGENTS.md` | Lo crea |
| Existe y tiene el bloque | Reemplaza solo el bloque |
| Existe sin el bloque | No toca nada y termina con error; con `--append` agrega el bloque al final |

El resultado no lleva fechas ni rutas locales, así que el mismo repo da siempre el mismo archivo.

## Cómo funciona `--claude`

`AGENTS.md` es la única fuente. `CLAUDE.md` solo lo importa con la línea `@AGENTS.md`.

Desde la versión 2.1.277, [Claude Code lee `AGENTS.md`](https://code.claude.com/docs/en/memory) si no hay un `CLAUDE.md`. Si lo hay, por defecto lee solo ese. Por eso la opción sirve sobre todo cuando ya existe un `CLAUDE.md`: agrega la línea al principio y conserva el resto. Sin la opción, repo-brief avisa del problema y no toca el archivo.

## Qué queda para después

- Puntaje de preparación y mínimo exigible en CI.
- Aviso de archivos desactualizados en CI.
- Reglas de Cursor y formatos de otros agentes.
- Afinar el texto con la IA del usuario.
- App de GitHub y versión para equipos.
- Publicación en crates.io, npm o Homebrew.

## Límites conocidos

- Otros lenguajes, como Ruby, PHP o C#, se reconocen, pero sin sus comandos.
- Si un proyecto tiene Gradle y Maven a la vez, se informa solo Gradle.
- El propósito de un script se deduce de su nombre, no de lo que hace.

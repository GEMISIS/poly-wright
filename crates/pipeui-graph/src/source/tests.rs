//! Where a text's Mermaid source is.

use super::*;

#[test]
fn the_source_is_the_first_mermaid_block_or_the_whole_text() {
    let text = "```rust\nfn main() {}\n```\n> ```mermaid\n\n```Mermaid\nflowchart LR\nA-->B\n```\n\n```mermaid\nflowchart TD\nC-->D";
    let blocks = mermaid_blocks(text);
    assert_eq!(
        blocks,
        [
            Source {
                before: 6,
                text: "flowchart LR\nA-->B".to_owned()
            },
            Source {
                before: 11,
                text: "flowchart TD\nC-->D".to_owned()
            }
        ]
    );
    assert_eq!(source_of(text), blocks[0]);
    assert_eq!(
        source_of("flowchart TD\nA-->B"),
        Source {
            before: 0,
            text: "flowchart TD\nA-->B".to_owned()
        }
    );
    assert!(mermaid_blocks("```\ncode").is_empty());
}

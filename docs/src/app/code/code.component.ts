import {
  AfterViewInit,
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  input,
  viewChild,
} from '@angular/core';
import Prism from 'prismjs';
// Side-effect imports register the languages on the global Prism instance.
import 'prismjs/components/prism-rust';
import 'prismjs/components/prism-toml';
import 'prismjs/components/prism-bash';
import 'prismjs/components/prism-json';

export type CodeLang = 'rust' | 'toml' | 'bash' | 'json' | 'text';

/**
 * Renders a Prism-highlighted code block with the Catppuccin Mocha theme.
 *
 * ```html
 * <app-code lang="rust" [code]="snippet" />
 * ```
 *
 * Snippets live in fields: JSONPath is full of `@`, `{` and `[`, which a
 * template would have to escape.
 */
@Component({
  selector: 'app-code',
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <pre class="code-block" [class]="'language-' + lang()"><code #codeEl [class]="'language-' + lang()">{{ code() }}</code></pre>
  `,
  styles: [
    `
      :host {
        display: block;
      }
      .code-block {
        margin: 0 0 16px 0;
      }
    `,
  ],
})
export class CodeComponent implements AfterViewInit {
  readonly lang = input<CodeLang>('rust');
  readonly code = input('');

  private readonly codeEl = viewChild.required<ElementRef<HTMLElement>>('codeEl');

  ngAfterViewInit(): void {
    Prism.highlightElement(this.codeEl().nativeElement);
  }
}

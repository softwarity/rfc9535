import { Component, CUSTOM_ELEMENTS_SCHEMA } from '@angular/core';
import { RouterOutlet, RouterLink, RouterLinkActive } from '@angular/router';
import { MatIconModule } from '@angular/material/icon';

interface DocLink {
  path: string;
  label: string;
  icon: string;
}

@Component({
  selector: 'app-root',
  imports: [RouterOutlet, RouterLink, RouterLinkActive, MatIconModule],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './app.component.html',
  styleUrl: './app.component.scss',
})
export class AppComponent {
  /** Moves the focus to the page's content (the router owns the URL's hash). */
  protected skipToContent(event: Event): void {
    event.preventDefault();
    document.getElementById('content')?.focus();
  }

  protected readonly links: DocLink[] = [
    { path: '/', label: 'Overview', icon: 'home' },
    { path: '/quick-start', label: 'Quick start', icon: 'rocket_launch' },
    { path: '/jsonpath', label: 'JSONPath', icon: 'account_tree' },
    { path: '/api', label: 'API', icon: 'code' },
    { path: '/modes', label: 'Two modes', icon: 'alt_route' },
    { path: '/safety', label: 'Untrusted input', icon: 'shield' },
    { path: '/conformance', label: 'Conformance', icon: 'fact_check' },
    { path: '/performance', label: 'Performance', icon: 'speed' },
    { path: '/comparison', label: 'Comparison', icon: 'compare_arrows' },
  ];
}

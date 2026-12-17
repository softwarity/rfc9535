import { Routes } from '@angular/router';

export const routes: Routes = [
  {
    path: '',
    title: 'Overview - rfc9535',
    pathMatch: 'full',
    loadComponent: () => import('./pages/overview.component').then((m) => m.OverviewComponent),
  },
  {
    path: 'quick-start',
    title: 'Quick start - rfc9535',
    loadComponent: () => import('./pages/quick-start.component').then((m) => m.QuickStartComponent),
  },
  {
    path: 'jsonpath',
    title: 'JSONPath - rfc9535',
    loadComponent: () => import('./pages/jsonpath.component').then((m) => m.JsonPathComponent),
  },
  {
    path: 'api',
    title: 'API - rfc9535',
    loadComponent: () => import('./pages/api.component').then((m) => m.ApiComponent),
  },
  {
    path: 'modes',
    title: 'Two modes - rfc9535',
    loadComponent: () => import('./pages/modes.component').then((m) => m.ModesComponent),
  },
  {
    path: 'safety',
    title: 'Untrusted input - rfc9535',
    loadComponent: () => import('./pages/safety.component').then((m) => m.SafetyComponent),
  },
  {
    path: 'conformance',
    title: 'Conformance - rfc9535',
    loadComponent: () => import('./pages/conformance.component').then((m) => m.ConformanceComponent),
  },
  {
    path: 'comparison',
    title: 'Comparison - rfc9535',
    loadComponent: () => import('./pages/comparison.component').then((m) => m.ComparisonComponent),
  },
  {
    path: 'performance',
    title: 'Performance - rfc9535',
    loadComponent: () => import('./pages/performance.component').then((m) => m.PerformanceComponent),
  },
  { path: '**', redirectTo: '' },
];

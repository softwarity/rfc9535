import { Routes } from '@angular/router';

export const routes: Routes = [
  {
    path: '',
    pathMatch: 'full',
    loadComponent: () => import('./pages/overview.component').then((m) => m.OverviewComponent),
  },
  {
    path: 'quick-start',
    loadComponent: () => import('./pages/quick-start.component').then((m) => m.QuickStartComponent),
  },
  {
    path: 'jsonpath',
    loadComponent: () => import('./pages/jsonpath.component').then((m) => m.JsonPathComponent),
  },
  {
    path: 'api',
    loadComponent: () => import('./pages/api.component').then((m) => m.ApiComponent),
  },
  {
    path: 'safety',
    loadComponent: () => import('./pages/safety.component').then((m) => m.SafetyComponent),
  },
  {
    path: 'conformance',
    loadComponent: () => import('./pages/conformance.component').then((m) => m.ConformanceComponent),
  },
  {
    path: 'performance',
    loadComponent: () => import('./pages/performance.component').then((m) => m.PerformanceComponent),
  },
  { path: '**', redirectTo: '' },
];

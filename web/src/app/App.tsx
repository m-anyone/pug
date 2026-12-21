import { lazy, Suspense, useEffect } from 'react';
import { Navigate, Route, Routes, useLocation } from 'react-router';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { readSession } from '../api/client';
import { Settings } from '../settings/Settings';
import { Failure, Pending } from '../shared/Feedback';
import { Status } from '../status/Status';
import { Layout } from './Layout';
import styles from './app.module.css';

const System = lazy(() => import('../system/System'));
const Reboot = lazy(() => import('../reboot/Reboot'));
const Login = lazy(() => import('../login/Login'));

export function App() {
  const client = useQueryClient();
  const location = useLocation();
  const session = useQuery({
    queryKey: ['session'],
    queryFn: ({ signal }) => readSession(signal),
  });

  useEffect(() => {
    // A second tab may have renewed the cookie while the request was in flight.
    const expired = () => { void client.invalidateQueries({ queryKey: ['session'] }); };
    window.addEventListener('pug:expired', expired);
    return () => window.removeEventListener('pug:expired', expired);
  }, [client]);

  useEffect(() => {
    if (session.data === null) {
      client.removeQueries({ predicate: (query) => query.queryKey[0] !== 'session' });
    }
  }, [client, session.data]);

  if (session.isPending) return <div className={styles.center}><Pending /></div>;
  if (session.isError && !session.data) {
    return <div className={styles.center}><Failure error={session.error} retry={session.refetch} /></div>;
  }
  if (!session.data) {
    if (location.pathname !== '/login') {
      return <Navigate to="/login" replace state={{ from: location.pathname }} />;
    }
    return <Suspense fallback={<Pending />}><Login /></Suspense>;
  }

  const from = location.state?.from;
  const redirect = ['/reboot', '/system', '/settings'].includes(from) ? from : '/';
  return (
    <Layout username={session.data.username}>
      <Routes>
        <Route path="/" element={<Status />} />
        <Route path="/reboot" element={<Suspense fallback={<Pending />}><Reboot /></Suspense>} />
        <Route path="/system" element={<Suspense fallback={<Pending />}><System /></Suspense>} />
        <Route path="/settings" element={<Settings />} />
        <Route path="*" element={<Navigate to={redirect} replace />} />
      </Routes>
    </Layout>
  );
}
